use std::mem::size_of;

// ==========================================
// 1. 开放行为契约：细粒度 Trait
// ==========================================
trait Renderable {
    fn render(&self, children_html: &str) -> String;

    // 【坑演示：where Self: Sized 豁免】
    // 泛型方法本身不兼容 dyn Trait；加上 where Self: Sized 后，
    // 静态分发时照常可用，转成 dyn Renderable 时该方法不进入 vtable，避免拖死整个 Trait。
    fn render_wrapped<T: std::fmt::Display>(&self, wrapper: T, children_html: &str) -> String
    where
        Self: Sized,
    {
        format!("<{wrapper}>{}</{wrapper}>", self.render(children_html))
    }
}

trait Clickable {
    fn on_click(&mut self);
}

// 【合并 Supertrait】
// 胖指针只有一个 vtable_ptr 槽位，不能直接写 Box<dyn Renderable + Clickable>；
// 定义合并 Supertrait 后，编译器会把两个 Trait 的方法指针合成一张统一 vtable。
trait Interactive: Renderable + Clickable {}
impl<T: Renderable + Clickable> Interactive for T {}

// ==========================================
// 2. 封闭变体：enum（栈上值语义，编译期穷举）
// ==========================================
enum ControlKind {
    TextInput { value: String },
    Checkbox { checked: bool },
}

impl ControlKind {
    fn render(&self) -> String {
        match self {
            ControlKind::TextInput { value } => format!("<input type='text' value='{value}' />"),
            ControlKind::Checkbox { checked } => {
                format!("<input type='checkbox' checked={checked} />")
            }
        }
    }

    fn on_click(&mut self) {
        if let ControlKind::Checkbox { checked } = self {
            *checked = !*checked;
        }
    }
}

enum NodeKind {
    // 封闭内置节点：栈上值语义
    Element { tag: &'static str },
    Text(String),
    Control(ControlKind),
    // 开放自定义组件：外部可无限扩展，通过 16 字节胖指针抹平具体类型
    Custom(Box<dyn Renderable>),
    InteractiveCustom(Box<dyn Interactive>),
}

// ==========================================
// 3. 树节点本身：组合 children，树拓扑与节点能力彻底正交
// ==========================================
struct DomNode {
    kind: NodeKind,
    children: Vec<DomNode>,
}

impl DomNode {
    fn element(tag: &'static str, children: Vec<DomNode>) -> Self {
        Self {
            kind: NodeKind::Element { tag },
            children,
        }
    }

    fn text(s: impl Into<String>) -> Self {
        Self {
            kind: NodeKind::Text(s.into()),
            children: vec![],
        }
    }

    fn control(c: ControlKind) -> Self {
        Self {
            kind: NodeKind::Control(c),
            children: vec![],
        }
    }

    fn custom(w: impl Renderable + 'static, children: Vec<DomNode>) -> Self {
        Self {
            kind: NodeKind::Custom(Box::new(w)),
            children,
        }
    }

    fn interactive(w: impl Interactive + 'static, children: Vec<DomNode>) -> Self {
        Self {
            kind: NodeKind::InteractiveCustom(Box::new(w)),
            children,
        }
    }

    fn render(&self) -> String {
        let inner: String = self.children.iter().map(DomNode::render).collect();
        match &self.kind {
            NodeKind::Element { tag } => format!("<{tag}>{inner}</{tag}>"),
            NodeKind::Text(s) => s.clone(),
            NodeKind::Control(c) => c.render(),
            NodeKind::Custom(w) => w.render(&inner),
            NodeKind::InteractiveCustom(w) => w.render(&inner),
        }
    }

    fn click(&mut self) {
        match &mut self.kind {
            NodeKind::Control(c) => c.on_click(),
            NodeKind::InteractiveCustom(w) => w.on_click(),
            _ => {},
        }
    }
}

// ==========================================
// 4. 两个外部自定义组件：尺寸不同，但本体均无隐藏 vptr 头
// ==========================================
struct SparklineWidget {
    points: Vec<u32>, // 64 位下 24 字节
}

impl Renderable for SparklineWidget {
    fn render(&self, _children_html: &str) -> String {
        format!("<sparkline points={} />", self.points.len())
    }
}

struct CounterButton {
    clicks: u32, // 仅 4 字节！同时实现 Renderable + Clickable，自动获得 Interactive
}

impl Renderable for CounterButton {
    fn render(&self, children_html: &str) -> String {
        format!("<button clicks={}>{children_html}</button>", self.clicks)
    }
}

impl Clickable for CounterButton {
    fn on_click(&mut self) {
        self.clicks += 1;
    }
}

// ==========================================
// 5. 【坑演示：Trait 对象默认生命周期】
// Box<dyn Renderable> 默认等价于 Box<dyn Renderable + 'static>。
// 内部借用了局部字符串时，必须显式覆写成 + 'a，否则编译报错。
// ==========================================
struct TempBanner<'a> {
    title: &'a str,
}

impl Renderable for TempBanner<'_> {
    fn render(&self, _children_html: &str) -> String {
        format!("<banner>{}</banner>", self.title)
    }
}

fn make_temp_banner<'a>(title: &'a str) -> Box<dyn Renderable + 'a> {
    Box::new(TempBanner { title })
}

fn main() {
    // 1. 组装真实嵌套树：
    // 不可交互 div -> 可交互 CounterButton -> 不可交互 Text + 不可交互 SparklineWidget
    let mut root = DomNode::element(
        "div",
        vec![
            DomNode::interactive(
                CounterButton { clicks: 0 },
                vec![
                    DomNode::text("点赞 "),
                    DomNode::custom(SparklineWidget { points: vec![1, 4, 2] }, vec![]),
                ],
            ),
            DomNode::control(ControlKind::Checkbox { checked: false }),
            DomNode::control(ControlKind::TextInput {
                value: "Rust".into(),
            }),
        ],
    );

    println!("点击前: {}", root.render());
    root.children[0].click();
    root.children[1].click();
    root.children[0].children[0].click(); // 不可交互文本节点，安全无事发生
    println!("点击后: {}\n", root.render());

    // 2. 验证非侵入式布局：对象本体纯净，vtable_ptr 只在胖指针一侧
    println!("=== 内存布局验证 ===");
    println!("CounterButton 本体大小:       {} B", size_of::<CounterButton>());
    println!("SparklineWidget 本体大小:     {} B", size_of::<SparklineWidget>());
    println!("&CounterButton 瘦指针大小:    {} B", size_of::<&CounterButton>());
    println!("Box<dyn Renderable> 胖指针:   {} B", size_of::<Box<dyn Renderable>>());
    println!("Box<dyn Interactive> 胖指针:  {} B\n", size_of::<Box<dyn Interactive>>());

    // 3. 验证 where Self: Sized 豁免：具体类型静态调用合法，dyn Renderable 上不可调用
    let spark = SparklineWidget { points: vec![3, 1, 4] };
    println!("静态调用泛型方法: {}", spark.render_wrapped("section", ""));

    // 4. 验证带局部借用的 Trait 对象（显式 + 'a 覆写默认 'static）
    let local_title = String::from("限时公告");
    let banner: Box<dyn Renderable + '_> = make_temp_banner(&local_title);
    println!("局部借用 Trait 对象: {}", banner.render(""));
}
