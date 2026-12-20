import { defineConfig } from 'vitepress'

export default defineConfig({
  base: '/pl-lens/',
  lang: 'zh-CN',
  title: 'PL Lens',
  description: '单仓多书：PL 跨语言核心对比总书 + Rust / C++ / Go / Python 独立工程专书',
  lastUpdated: true,
  themeConfig: {
    nav: [
      { text: '首页', link: '/' },
      { text: 'PL 总书', link: '/pl/' },
      { text: 'Rust', link: '/rust/' },
      { text: 'C++', link: '/cpp/' },
      { text: 'Go', link: '/go/' },
      { text: 'Python', link: '/python/' },
      { text: 'Linux', link: '/linux/' },
      { text: '编程通识', link: '/cs/' }
    ],
    sidebar: {
      '/pl/': [
        {
          text: 'PL 总书',
          items: [{ text: '概览', link: '/pl/' }]
        },
        {
          text: '0. 坐标系',
          collapsed: false,
          items: [
            { text: '0.1 心智模型', link: '/pl/00-mindset/01-pl-coordinate-system' },
            { text: '0.2 尾延迟', link: '/pl/00-mindset/02-p99-latency-and-architecture' },
            { text: '0.3 编译器与 LLVM', link: '/pl/00-mindset/03-compiler-pipeline-and-llvm' }
          ]
        },
        {
          text: '1. 内存真相',
          collapsed: false,
          items: [
            { text: '1.1 栈与堆', link: '/pl/01-memory-truth/01-stack-heap-allocator' },
            { text: '1.2 缓存行', link: '/pl/01-memory-truth/02-alignment-cache-line' },
            { text: '1.3 未定义行为', link: '/pl/01-memory-truth/03-aliasing-and-ub' },
            { text: '1.4 浮点数', link: '/pl/01-memory-truth/04-float-and-fixed-point' }
          ]
        },
        {
          text: '2. 资源管理',
          collapsed: true,
          items: [
            { text: '2.1 所有权', link: '/pl/02-ownership-raii/01-rust-ownership-borrowing' },
            { text: '2.2 移动语义', link: '/pl/02-ownership-raii/02-cpp-raii-move' },
            { text: '2.3 智能指针', link: '/pl/02-ownership-raii/03-smart-pointers' },
            { text: '2.4 零堆分配', link: '/pl/02-ownership-raii/04-zero-allocation-arena' },
            { text: '2.5 Lab 1：定长池', link: '/pl/02-ownership-raii/05-lab1-pool-lru' }
          ]
        },
        {
          text: '3. 类型抽象',
          collapsed: true,
          items: [
            { text: '3.1 错误模型', link: '/pl/03-type-system/01-adt-error-handling' },
            { text: '3.2 零拷贝视图', link: '/pl/03-type-system/02-zero-copy-views' },
            { text: '3.3 派发成本', link: '/pl/03-type-system/03-static-vs-dynamic-dispatch' },
            { text: '3.4 Lab 2：解码器', link: '/pl/03-type-system/04-lab2-binary-json-decoder' }
          ]
        },
        {
          text: '4. 并发模型',
          collapsed: true,
          items: [
            { text: '4.1 数据竞争', link: '/pl/04-concurrency/01-send-sync-mutex' },
            { text: '4.2 内存序', link: '/pl/04-concurrency/02-atomics-memory-order' },
            { text: '4.3 Lab 3：无锁队列', link: '/pl/04-concurrency/03-lab3-spsc-ring-buffer' },
            { text: '4.4 协程', link: '/pl/04-concurrency/04-stackless-vs-stackful' },
            { text: '4.5 忙轮询', link: '/pl/04-concurrency/05-busy-polling-vs-epoll' }
          ]
        },
        {
          text: '5. 生产工程',
          collapsed: true,
          items: [
            { text: '5.1 构建与链接', link: '/pl/05-production/01-cargo-cmake-lto' },
            { text: '5.2 内存排错', link: '/pl/05-production/02-sanitizers-miri' },
            { text: '5.3 性能剖析', link: '/pl/05-production/03-perf-asm-benchmark' },
            { text: '5.4 Lab 4：Python FFI', link: '/pl/05-production/04-lab4-python-ffi' }
          ]
        }
      ],
      '/rust/': [
        {
          text: 'Rust 专书',
          items: [{ text: '概览', link: '/rust/' }]
        },
        {
          text: '1. 工具链',
          collapsed: false,
          items: [
            { text: '1.1 工具链与 Cargo', link: '/rust/01-toolchain/01-cargo-and-editions' }
          ]
        },
        {
          text: '2. 通用概念',
          collapsed: false,
          items: [
            { text: '2.1 变量与控制流', link: '/rust/02-concepts/01-basics' }
          ]
        },
        {
          text: '3. 数据建模',
          collapsed: false,
          items: [
            { text: '3.1 结构体与方法', link: '/rust/03-data-modeling/01-structs' },
            { text: '3.2 枚举与匹配', link: '/rust/03-data-modeling/02-enums' },
            { text: '3.3 集合与字符串', link: '/rust/03-data-modeling/03-collections' }
          ]
        },
        {
          text: '4. 类型系统',
          collapsed: false,
          items: [
            { text: '4.1 类型演进与类型观', link: '/rust/04-type-system/01-evolution-and-bounds' },
            { text: '4.2 Rust 类型全景与泛型', link: '/rust/04-type-system/02-types-and-generics' },
            { text: '4.3 Trait 行为契约', link: '/rust/04-type-system/03-traits' },
            { text: '4.4 类型转换', link: '/rust/04-type-system/04-type-conversions' }
          ]
        },
        {
          text: '5. 内存管理',
          collapsed: false,
          items: [
            { text: '5.1 所有权与 Drop', link: '/rust/05-memory/01-ownership' },
            { text: '5.2 借用与切片', link: '/rust/05-memory/02-borrowing' },
            { text: '5.3 智能指针', link: '/rust/05-memory/03-smart-pointers' },
            { text: '5.4 生命周期', link: '/rust/05-memory/04-lifetimes' }
          ]
        },
        {
          text: '6. 多线程',
          collapsed: false,
          items: [
            { text: '6.1 线程模型与通道', link: '/rust/06-concurrency/01-threads' },
            { text: '6.2 共享状态与同步原语', link: '/rust/06-concurrency/02-sync-primitives' },
            { text: '6.3 并发常用第三方库', link: '/rust/06-concurrency/03-concurrency-crates' }
          ]
        },
        {
          text: '7. 异步',
          collapsed: false,
          items: [
            { text: '7.1 异步演进与无栈状态机', link: '/rust/07-async/01-async-model' },
            { text: '7.2 运行时、Waker 与 Pin', link: '/rust/07-async/02-future-pin' },
            { text: '7.3 Tokio 用法与实战', link: '/rust/07-async/03-tokio-runtime' }
          ]
        },
        {
          text: '8. 高阶抽象与表达力',
          collapsed: false,
          items: [
            { text: '8.1 错误处理与失败建模', link: '/rust/08-abstractions/01-error-handling' },
            { text: '8.2 闭包与迭代器', link: '/rust/08-abstractions/02-functional' },
            { text: '8.3 OOP 与动态分发', link: '/rust/08-abstractions/03-oop-dispatch' },
            { text: '8.4 宏与元编程', link: '/rust/08-abstractions/04-macros' }
          ]
        },
        {
          text: '9. Unsafe 与底层边界',
          collapsed: true,
          items: [
            { text: '9.1 Unsafe、内存边界与 FFI', link: '/rust/09-low-level/01-unsafe-ffi' },
            { text: '9.2 标准库与编译器边界', link: '/rust/09-low-level/02-std-and-compiler' }
          ]
        },
        {
          text: '10. 工程组织与工具箱',
          collapsed: true,
          items: [
            { text: '10.1 模块、Crate 与 Workspace', link: '/rust/10-engineering/01-modules-workspace' },
            { text: '10.2 测试、检查与构建调优', link: '/rust/10-engineering/02-testing-and-build' },
            { text: '10.3 常用标准库与高频 Crate', link: '/rust/10-engineering/03-std-and-utils' }
          ]
        },
        {
          text: '附录',
          collapsed: false,
          items: [
            { text: '附录 1 速查表', link: '/rust/appendix/01-reference' },
            { text: '附录 2 Rust 版本治理', link: '/rust/appendix/02-version-governance' }
          ]
        }
      ],
      '/cpp/': [
        { text: 'C++ 专书', items: [{ text: '概览', link: '/cpp/' }] }
      ],
      '/go/': [
        { text: 'Go 专书', items: [{ text: '概览', link: '/go/' }] }
      ],
      '/python/': [
        { text: 'Python 专书', items: [{ text: '概览', link: '/python/' }] }
      ],
      '/linux/': [
        {
          text: 'Linux 专书',
          items: [
            { text: '概览', link: '/linux/' },
            { text: '01 内存全链路', link: '/linux/01-memory-hardware-to-vma' },
            { text: '02 进程、线程与调度器', link: '/linux/02-process-thread-scheduler' },
            { text: '03 I/O 多路复用', link: '/linux/03-io-multiplexing' }
          ]
        }
      ],
      '/cs/': [
        {
          text: '编程通识',
          items: [
            { text: '概览', link: '/cs/' },
            { text: '01 Unicode 与 UTF-8', link: '/cs/01-unicode-and-utf8' },
            { text: '02 哈希表与 HashDoS', link: '/cs/02-hashmap-swisstable-hashdos' },
            { text: '03 事务与并发控制', link: '/cs/03-transactions-and-concurrency-control' }
          ]
        }
      ]
    },
    socialLinks: [
      { icon: 'github', link: 'https://github.com/longDan1991/pl-lens' }
    ],
    search: {
      provider: 'local'
    },
    outline: {
      level: [2, 3],
      label: '本页目录'
    }
  }
})
