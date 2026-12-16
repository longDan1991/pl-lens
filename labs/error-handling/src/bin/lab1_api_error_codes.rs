use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use http_body_util::BodyExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tower::ServiceExt;

/// 1. 统一业务错误码（集中维护，杜绝魔法数字）
#[repr(u32)]
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum ErrorCode {
    InvalidParam = 40001,
    Unauthorized = 40101,
    UserNotFound = 40401,
    InsufficientBalance = 40901,
    InternalError = 50000,
}

/// 2. HTTP 边界层强类型错误：硬切分「可预期业务错误」与「内部未知错误」
#[derive(Debug, Error)]
pub enum AppError {
    #[error("invalid parameter: {0}")]
    InvalidParam(String),

    #[error("user {0} not found")]
    UserNotFound(u64),

    #[error("insufficient balance: need {need}, have {have}")]
    InsufficientBalance { need: u64, have: u64 },

    /// 内层 anyhow::Error 经由 #[from] 自动收口，不向外部泄露细节
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    fn meta(&self) -> (StatusCode, ErrorCode, String) {
        match self {
            AppError::InvalidParam(msg) => (
                StatusCode::BAD_REQUEST,
                ErrorCode::InvalidParam,
                msg.clone(),
            ),
            AppError::UserNotFound(_) => (
                StatusCode::NOT_FOUND,
                ErrorCode::UserNotFound,
                self.to_string(),
            ),
            AppError::InsufficientBalance { .. } => (
                StatusCode::CONFLICT,
                ErrorCode::InsufficientBalance,
                self.to_string(),
            ),
            AppError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ErrorCode::InternalError,
                "internal server error".to_string(),
            ),
        }
    }
}

#[derive(Serialize)]
struct ErrorBody {
    code: u32,
    message: String,
}

/// 3. 在框架边界统一完成日志上报与响应映射
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        if let AppError::Internal(err) = &self {
            // 完整错误链（Caused by）与 backtrace 仅打入内部观测日志
            tracing::error!(error = ?err, "unhandled internal error");
        }
        let (status, code, message) = self.meta();
        (
            status,
            Json(ErrorBody {
                code: code as u32,
                message,
            }),
        )
            .into_response()
    }
}

/// 4. 模拟内层数据访问：统一返回 anyhow::Result 并沿途挂载排查上下文
mod repo {
    use anyhow::{anyhow, Context, Result};

    pub struct User {
        pub id: u64,
        pub balance: u64,
    }

    pub async fn find_user(user_id: u64) -> Result<Option<User>> {
        match user_id {
            1 => Ok(Some(User {
                id: 1,
                balance: 100,
            })),
            // 模拟底层数据库故障（含内网地址等敏感信息）
            999 => Err(anyhow!(
                "connection reset by peer (pg://10.0.0.8:5432/ledger)"
            ))
            .with_context(|| format!("failed to query user_id={user_id} from users table")),
            _ => Ok(None),
        }
    }
}

#[derive(Deserialize)]
struct TransferReq {
    user_id: u64,
    amount: u64,
}

#[derive(Serialize)]
struct TransferResp {
    user_id: u64,
    remaining_balance: u64,
}

/// 5. 业务 Handler：内层 ? 自动转 AppError::Internal，业务分支返回明确变体
async fn transfer(Json(req): Json<TransferReq>) -> Result<Json<TransferResp>, AppError> {
    if req.amount == 0 {
        return Err(AppError::InvalidParam(
            "amount must be greater than 0".into(),
        ));
    }

    let user = repo::find_user(req.user_id)
        .await?
        .ok_or(AppError::UserNotFound(req.user_id))?;

    if user.balance < req.amount {
        return Err(AppError::InsufficientBalance {
            need: req.amount,
            have: user.balance,
        });
    }

    Ok(Json(TransferResp {
        user_id: user.id,
        remaining_balance: user.balance - req.amount,
    }))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();

    let app = Router::new().route("/transfer", post(transfer));

    let cases = [
        ("正常转账 (200)", json!({ "user_id": 1, "amount": 40 })),
        (
            "参数非法 (400 / 40001)",
            json!({ "user_id": 1, "amount": 0 }),
        ),
        (
            "用户不存在 (404 / 40401)",
            json!({ "user_id": 42, "amount": 10 }),
        ),
        (
            "余额不足 (409 / 40901)",
            json!({ "user_id": 1, "amount": 500 }),
        ),
        (
            "底层 DB 故障 (500 / 50000，客户端不泄露根因)",
            json!({ "user_id": 999, "amount": 10 }),
        ),
    ];

    for (label, payload) in cases {
        let req = Request::builder()
            .method("POST")
            .uri("/transfer")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(payload.to_string()))
            .expect("valid test request");

        let resp = app
            .clone()
            .oneshot(req)
            .await
            .expect("router service is infallible");
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .expect("read response body")
            .to_bytes();
        let body = String::from_utf8_lossy(&bytes);

        println!("=== {label} ===");
        println!("HTTP {status} | {body}\n");
    }
}
