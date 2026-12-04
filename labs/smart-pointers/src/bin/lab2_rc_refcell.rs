use std::cell::RefCell;
use std::rc::Rc;

// ============================================================
// 对照组 1：Box::clone 是深拷贝，多组件各自修改互不可见
// ============================================================

#[derive(Clone)]
struct BoxedState {
    count: i32,
}

fn demo_box_clone_isolated() {
    println!("=== Lab 2-A: Box::clone 是深拷贝，状态不同步 ===");
    let s1 = Box::new(RefCell::new(BoxedState { count: 0 }));
    let s2 = Box::clone(&s1); // 堆上复制了一份全新副本（且强迫类型实现 Clone）

    s1.borrow_mut().count += 10;
    println!(
        "  s1 修改后: s1.count={}, s2.count={}（各自独立，不是共享！）\n",
        s1.borrow().count,
        s2.borrow().count
    );
}

// ============================================================
// 对照组 2：Rc<RefCell<T>> 多组件共享同一份可变状态
// 注意：AppState 故意不 derive(Clone)，证明 Rc::clone 零拷贝且不要求 T: Clone
// ============================================================

struct AppState {
    count: i32,
    last_actor: String,
}

struct ActionButton {
    label: String,
    delta: i32,
    state: Rc<RefCell<AppState>>,
}

impl ActionButton {
    fn click(&self) {
        // 对外保持 &self，内部通过 RefCell 获取独占可变借用
        let mut s = self.state.borrow_mut();
        s.count += self.delta;
        s.last_actor = self.label.clone();
        println!(
            "  [{}] 点击 -> count={}, last_actor={}",
            self.label, s.count, s.last_actor
        );
    }
}

struct StatusBar {
    state: Rc<RefCell<AppState>>,
}

impl StatusBar {
    fn render(&self) {
        let s = self.state.borrow();
        println!(
            "  [StatusBar] 当前视图: count={}, last_actor={}",
            s.count, s.last_actor
        );
    }
}

fn demo_rc_refcell_shared_state() {
    println!("=== Lab 2-B: Rc<RefCell<T>> 多组件共享同一份可变状态 ===");
    let shared = Rc::new(RefCell::new(AppState {
        count: 0,
        last_actor: "init".into(),
    }));

    let btn_plus = ActionButton {
        label: "+5 按钮".into(),
        delta: 5,
        state: Rc::clone(&shared),
    };
    let btn_minus = ActionButton {
        label: "-2 按钮".into(),
        delta: -2,
        state: Rc::clone(&shared),
    };
    let bar = StatusBar {
        state: Rc::clone(&shared),
    };

    // 即使丢掉最初的 shared 变量，三个组件依然共同拥有这份堆状态
    drop(shared);
    println!(
        "  丢弃原始句柄后，组件共同持有的 strong_count = {}",
        Rc::strong_count(&bar.state)
    );

    btn_plus.click();
    btn_plus.click();
    btn_minus.click();
    bar.render();
}

fn main() {
    demo_box_clone_isolated();
    demo_rc_refcell_shared_state();
}
