use std::cell::RefCell;
use std::rc::{Rc, Weak};

struct Subscriber {
    name: String,
    received: Vec<String>,
}

impl Subscriber {
    fn new(name: &str) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            name: name.into(),
            received: vec![],
        }))
    }

    fn on_event(&mut self, event: &str) {
        self.received.push(event.into());
        println!("    -> [{}] 收到事件: '{}'", self.name, event);
    }
}

impl Drop for Subscriber {
    fn drop(&mut self) {
        println!("  [Drop Subscriber] {} 已销毁", self.name);
    }
}

// ============================================================
// 对照组 1：EventBus 持有 Rc -> 业务侧 drop 后仍被总线强行“续命”（幽灵监听器）
// ============================================================

struct LeakyEventBus {
    listeners: Vec<Rc<RefCell<Subscriber>>>,
}

impl LeakyEventBus {
    fn subscribe(&mut self, sub: Rc<RefCell<Subscriber>>) {
        self.listeners.push(sub);
    }

    fn publish(&self, event: &str) {
        println!("  [LeakyBus] 广播 '{}' (监听器数={}):", event, self.listeners.len());
        for sub in &self.listeners {
            sub.borrow_mut().on_event(event);
        }
    }
}

fn demo_leaky_event_bus() {
    println!("=== Lab 4-A: 总线存 Rc 导致业务对象销毁失败（幽灵回调）===");
    let mut bus = LeakyEventBus { listeners: vec![] };
    {
        let panel = Subscriber::new("TempPanel");
        bus.subscribe(Rc::clone(&panel));
        bus.publish("init");
        println!("  业务侧准备销毁 TempPanel...");
    } // panel 离开作用域，但 bus 还攥着 1 份 Rc，TempPanel 根本不会 Drop！

    // 已经“销毁”的组件依然在收事件
    bus.publish("after_panel_closed");
    println!("  注意：直到整个 bus 离开作用域，TempPanel 才会被迫释放\n");
}

// ============================================================
// 对照组 2：EventBus 持有 Weak -> 业务侧拥有生死权，总线广播时自动清理失效监听器
// ============================================================

struct SafeEventBus {
    listeners: Vec<Weak<RefCell<Subscriber>>>,
}

impl SafeEventBus {
    fn subscribe(&mut self, sub: &Rc<RefCell<Subscriber>>) {
        self.listeners.push(Rc::downgrade(sub));
    }

    fn publish(&mut self, event: &str) {
        println!("  [SafeBus] 广播 '{}' (清理前 Weak 数={}):", event, self.listeners.len());
        // retain: upgrade() 成功则投递并保留；返回 None 说明业务侧已销毁，顺手清理
        self.listeners.retain(|weak| match weak.upgrade() {
            Some(sub) => {
                sub.borrow_mut().on_event(event);
                true
            }
            None => {
                println!("    -> 发现已失效监听器，自动移除");
                false
            }
        });
        println!("  [SafeBus] 广播完毕，剩余活跃监听器数={}", self.listeners.len());
    }
}

fn demo_safe_event_bus() {
    println!("=== Lab 4-B: 总线存 Weak，业务销毁即刻 Drop + 广播自动清理 ===");
    let mut bus = SafeEventBus { listeners: vec![] };

    let main_view = Subscriber::new("MainView");
    bus.subscribe(&main_view);

    {
        let popup = Subscriber::new("TempPopup");
        bus.subscribe(&popup);
        bus.publish("user_login");
        println!("  业务侧关闭 TempPopup...");
    } // TempPopup 在此处立刻 Drop，SafeBus 的 Weak 不会替它续命

    bus.publish("theme_changed");
}

fn main() {
    demo_leaky_event_bus();
    demo_safe_event_bus();
}
