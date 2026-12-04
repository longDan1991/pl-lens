use std::cell::RefCell;
use std::rc::{Rc, Weak};

// ============================================================
// 对照组 1：父子双向都用 Rc -> 形成环，离开作用域后永远不 Drop（内存泄漏）
// ============================================================

struct LeakyNode {
    name: String,
    parent: RefCell<Option<Rc<LeakyNode>>>,
    children: RefCell<Vec<Rc<LeakyNode>>>,
}

impl Drop for LeakyNode {
    fn drop(&mut self) {
        println!("  [Drop LeakyNode] {}", self.name);
    }
}

fn demo_rc_cycle_leak() {
    println!("=== Lab 3-A: 双向 Rc 导致循环引用泄漏 ===");
    {
        let root = Rc::new(LeakyNode {
            name: "root".into(),
            parent: RefCell::new(None),
            children: RefCell::new(vec![]),
        });
        let child = Rc::new(LeakyNode {
            name: "child".into(),
            parent: RefCell::new(Some(Rc::clone(&root))), // child -> root (strong)
            children: RefCell::new(vec![]),
        });
        root.children.borrow_mut().push(Rc::clone(&child)); // root -> child (strong)

        println!(
            "  离开作用域前: root.strong={}, child.strong={}",
            Rc::strong_count(&root),
            Rc::strong_count(&child)
        );
    }
    // 离开作用域后：root 计数 2->1，child 计数 2->1，两者互相拉住，谁都无法归零
    println!("  已离开作用域（注意上方没有任何 Drop 日志 -> 内存已泄漏！）\n");
}

// ============================================================
// 对照组 2：父 -> 子用 Rc，子 -> 父用 Weak -> 打破环，正常析构
// ============================================================

struct SafeNode {
    name: String,
    parent: RefCell<Weak<SafeNode>>, // 非拥有型弱引用：不延长父节点寿命
    children: RefCell<Vec<Rc<SafeNode>>>,
}

impl Drop for SafeNode {
    fn drop(&mut self) {
        println!("  [Drop SafeNode] {}", self.name);
    }
}

fn demo_weak_breaks_cycle() {
    println!("=== Lab 3-B: 用 Weak 破环，正常析构 ===");
    {
        let root = Rc::new(SafeNode {
            name: "root".into(),
            parent: RefCell::new(Weak::new()),
            children: RefCell::new(vec![]),
        });
        let child = Rc::new(SafeNode {
            name: "child".into(),
            parent: RefCell::new(Rc::downgrade(&root)), // Weak: 只加 weak_count
            children: RefCell::new(vec![]),
        });
        root.children.borrow_mut().push(Rc::clone(&child));

        println!(
            "  离开作用域前: root(strong={}, weak={}), child(strong={}, weak={})",
            Rc::strong_count(&root),
            Rc::weak_count(&root),
            Rc::strong_count(&child),
            Rc::weak_count(&child)
        );

        // 子节点向上导航：必须 upgrade() 临时升级为 Option<Rc<SafeNode>>
        if let Some(p) = child.parent.borrow().upgrade() {
            println!("  child 向上查到父节点: {}", p.name);
        };
    }
    println!("  已离开作用域（上方两个节点均已干净 Drop）\n");
}

// ============================================================
// 对照组 3：父节点提前销毁后，Weak::upgrade() 安全返回 None（绝不悬垂）
// ============================================================

fn demo_weak_after_parent_dropped() {
    println!("=== Lab 3-C: 父节点销毁后，Weak 自动失效而非悬垂 ===");
    let child = Rc::new(SafeNode {
        name: "orphan_child".into(),
        parent: RefCell::new(Weak::new()),
        children: RefCell::new(vec![]),
    });

    {
        let temp_parent = Rc::new(SafeNode {
            name: "temp_parent".into(),
            parent: RefCell::new(Weak::new()),
            children: RefCell::new(vec![Rc::clone(&child)]),
        });
        *child.parent.borrow_mut() = Rc::downgrade(&temp_parent);
        println!(
            "  内层作用域内 upgrade(): {:?}",
            child.parent.borrow().upgrade().map(|p| p.name.clone())
        );
    } // temp_parent 在此处立刻 Drop，child 的 Weak 不会给它“续命”

    println!(
        "  内层作用域外 upgrade(): {:?}",
        child.parent.borrow().upgrade().map(|p| p.name.clone())
    );
}

fn main() {
    demo_rc_cycle_leak();
    demo_weak_breaks_cycle();
    demo_weak_after_parent_dropped();
}
