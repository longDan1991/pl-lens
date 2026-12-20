use std::marker::PhantomData;
use std::mem::size_of;

// ==========================================
// 1. ZST（零大小类型）状态标记：纯编译期存在，运行期占 0 字节
// ==========================================
struct Created;
struct Paid;
struct Shipped;
struct Completed;
struct Cancelled;

// ==========================================
// 2. Type-State 订单：同一份字段布局，用泛型参数 State 在编译期隔离合法操作
// ==========================================
struct Order<State> {
    id: u64,
    item: String,
    amount_cents: u64,
    tracking_no: Option<String>,
    _state: PhantomData<State>,
}

// 所有状态共享的只读访问方法
impl<S> Order<S> {
    fn id(&self) -> u64 {
        self.id
    }

    fn item(&self) -> &str {
        &self.item
    }

    fn amount_cents(&self) -> u64 {
        self.amount_cents
    }
}

impl Order<Created> {
    fn new(id: u64, item: impl Into<String>, amount_cents: u64) -> Self {
        Self {
            id,
            item: item.into(),
            amount_cents,
            tracking_no: None,
            _state: PhantomData,
        }
    }

    // 只有未支付的订单允许改价/使用优惠
    fn apply_discount(&mut self, discount_cents: u64) {
        self.amount_cents = self.amount_cents.saturating_sub(discount_cents);
    }

    // 按值消费 self：流转后旧的 Order<Created> 立即失效，无法再改价或重复支付
    fn pay(self) -> Order<Paid> {
        Order {
            id: self.id,
            item: self.item,
            amount_cents: self.amount_cents,
            tracking_no: self.tracking_no,
            _state: PhantomData,
        }
    }

    fn cancel(self) -> Order<Cancelled> {
        Order {
            id: self.id,
            item: self.item,
            amount_cents: self.amount_cents,
            tracking_no: self.tracking_no,
            _state: PhantomData,
        }
    }
}

impl Order<Paid> {
    fn ship(self, tracking_no: impl Into<String>) -> Order<Shipped> {
        Order {
            id: self.id,
            item: self.item,
            amount_cents: self.amount_cents,
            tracking_no: Some(tracking_no.into()),
            _state: PhantomData,
        }
    }

    fn refund(self) -> Order<Cancelled> {
        Order {
            id: self.id,
            item: self.item,
            amount_cents: self.amount_cents,
            tracking_no: self.tracking_no,
            _state: PhantomData,
        }
    }
}

impl Order<Shipped> {
    fn tracking_no(&self) -> &str {
        self.tracking_no.as_deref().unwrap_or("")
    }

    fn confirm_delivery(self) -> Order<Completed> {
        Order {
            id: self.id,
            item: self.item,
            amount_cents: self.amount_cents,
            tracking_no: self.tracking_no,
            _state: PhantomData,
        }
    }
}

impl Order<Completed> {
    fn receipt(&self) -> String {
        format!(
            "订单 #{} [{}] 已签收，实付 {:.2} 元，运单号: {}",
            self.id(),
            self.item(),
            self.amount_cents() as f64 / 100.0,
            self.tracking_no.as_deref().unwrap_or("无"),
        )
    }
}

impl Order<Cancelled> {
    fn summary(&self) -> String {
        format!("订单 #{} [{}] 已取消", self.id(), self.item())
    }
}

// ==========================================
// 3. 边界对照：运行期动态状态 / 异构订单集合必须退回 enum
// ==========================================
enum DynamicOrder {
    Created(Order<Created>),
    Paid(Order<Paid>),
    Shipped(Order<Shipped>),
}

impl DynamicOrder {
    fn from_db_row(status: &str, id: u64, item: &str, amount_cents: u64) -> Self {
        let created = Order::new(id, item, amount_cents);
        match status {
            "paid" => DynamicOrder::Paid(created.pay()),
            "shipped" => DynamicOrder::Shipped(created.pay().ship("SF-9981")),
            _ => DynamicOrder::Created(created),
        }
    }

    fn describe(&self) -> String {
        match self {
            DynamicOrder::Created(o) => format!("#{} {} [待支付]", o.id(), o.item()),
            DynamicOrder::Paid(o) => format!("#{} {} [待发货]", o.id(), o.item()),
            DynamicOrder::Shipped(o) => {
                format!("#{} {} [运输中: {}]", o.id(), o.item(), o.tracking_no())
            }
        }
    }
}

fn main() {
    // 1. 正常单向流转：Created -> Paid -> Shipped -> Completed
    let mut order = Order::new(1001, "机械键盘", 49900);
    order.apply_discount(5000);

    let paid = order.pay();
    let shipped = paid.ship("SF-123456");
    println!("已发货，运单号: {}", shipped.tracking_no());

    let completed = shipped.confirm_delivery();
    println!("{}\n", completed.receipt());

    // 2. 其他合法分支：未支付取消 / 已支付退款
    let cancelled1 = Order::new(1002, "降噪耳机", 129900).cancel();
    let cancelled2 = Order::new(1003, "显示器支架", 29900).pay().refund();
    println!("{}", cancelled1.summary());
    println!("{}\n", cancelled2.summary());

    // ==========================================
    // 【编译期排雷反例】取消下面任意一行注释，直接看到编译期拦死：
    // ==========================================
    // let unpaid = Order::new(2001, "鼠标", 19900);
    // unpaid.ship("SF-000");                 // ❌ 未支付不能发货：Order<Created> 上没有 ship 方法
    // let mut paid2 = unpaid.pay();
    // paid2.apply_discount(1000);            // ❌ 已支付不能改价：Order<Paid> 上没有 apply_discount 方法
    // println!("{}", unpaid.id());           // ❌ 状态流转已消费旧句柄：use of moved value: `unpaid`
    // let c = Order::new(2002, "键帽", 9900).cancel();
    // c.pay();                               // ❌ 已取消不能再支付：Order<Cancelled> 上没有 pay 方法

    // 3. 验证零内存开销：ZST + PhantomData 不占任何字节
    println!("=== 零开销布局验证 ===");
    println!("PhantomData<Created> 大小: {} B", size_of::<PhantomData<Created>>());
    println!("Order<Created> 大小:       {} B", size_of::<Order<Created>>());
    println!("Order<Paid> 大小:          {} B", size_of::<Order<Paid>>());
    println!("Order<Completed> 大小:     {} B\n", size_of::<Order<Completed>>());

    // 4. 边界对照：从外部数据还原状态，或把不同状态的订单装进同一个 Vec，退回 enum
    println!("=== 运行期异构集合（退回 enum） ===");
    let rows = [
        ("created", 3001, "USB-C 扩展坞", 15900),
        ("paid", 3002, "人体工学椅", 189900),
        ("shipped", 3003, "4K 显示器", 249900),
    ];
    let orders: Vec<DynamicOrder> = rows
        .into_iter()
        .map(|(st, id, item, amt)| DynamicOrder::from_db_row(st, id, item, amt))
        .collect();
    for o in &orders {
        println!("{}", o.describe());
    }
}
