//! Native modules from script: step 8 of `docs/archive/language-build-log.md`. The Rust here is
//! written as an app's `native/` crate writes it, with `#[rux::export]`, and
//! installed as the generated registration installs it.

extern crate rux_native as rux;

use std::time::{Duration, Instant};

use rux_script::{link, Builder, Engine};

pub mod shop {
    use std::sync::Mutex;

    #[rux::export]
    pub struct Product {
        pub id: u64,
        pub name: String,
        pub price: f64,
    }

    #[rux::export]
    impl Product {
        pub fn discounted(&self, off: f64) -> f64 {
            self.price * (1.0 - off)
        }
    }

    #[rux::resource]
    pub struct Cart {
        items: Mutex<Vec<u64>>,
    }

    #[rux::export]
    impl Cart {
        pub fn add(&self, id: u64) -> i64 {
            let mut items = self.items.lock().unwrap();
            items.push(id);
            items.len() as i64
        }

        pub async fn checkout(&self) -> Result<String, std::fmt::Error> {
            let n = self.items.lock().unwrap().len();
            if n == 0 {
                return Err(std::fmt::Error);
            }
            Ok(format!("{n} items"))
        }
    }

    #[rux::export]
    pub fn open_cart() -> Cart {
        Cart { items: Mutex::new(Vec::new()) }
    }

    #[rux::export]
    pub fn cheapest(items: Vec<Product>) -> Option<Product> {
        items.into_iter().min_by(|a, b| a.price.total_cmp(&b.price))
    }

    /// Fields not in alphabetical order, so a sorted display would show.
    #[rux::export]
    pub struct Spot {
        pub y: i64,
        pub x: i64,
    }

    #[rux::export]
    pub fn spot() -> Spot {
        Spot { y: 2, x: 1 }
    }

    #[rux::export]
    pub fn big() -> u64 {
        u64::MAX
    }

    #[rux::export]
    pub fn byte(n: u8) -> u8 {
        n
    }

    #[rux::export]
    pub async fn lookup(id: i64) -> String {
        std::thread::sleep(std::time::Duration::from_millis(5));
        format!("product {id}")
    }
}

fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut m = rux::Module::new("nt_shop");
        for e in [
            shop::Product::__rux_type(),
            shop::Product::__rux_methods(),
            shop::Cart::__rux_type(),
            shop::Cart::__rux_methods(),
            shop::__rux_export_open_cart(),
            shop::__rux_export_cheapest(),
            shop::Spot::__rux_type(),
            shop::__rux_export_spot(),
            shop::__rux_export_big(),
            shop::__rux_export_byte(),
            shop::__rux_export_lookup(),
        ]
        .into_iter()
        .flatten()
        {
            m.add(e);
        }
        m.install();
    });
}

fn engine(src: &str) -> Engine {
    install();
    let alias = link::Alias { local: "shop".into(), target: link::Target::Module("native/nt_shop".into()), line: 1 };
    let mut b = Builder::new();
    b.aliases(vec![alias]);
    let e = b.build(src).unwrap_or_else(|e| panic!("{src}\n{e:?}"));
    let findings = e.check_types(&e.linked_context(&Default::default()));
    let errors: Vec<_> = findings.iter().filter(|f| f.is_error).collect();
    assert!(errors.is_empty(), "{src}\n{errors:#?}");
    e
}

fn show(e: &mut Engine, expr: &str) -> String {
    e.eval_display(expr, &[])
}

fn settle(e: &mut Engine) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let ready = e.collect_answers();
        if !ready.is_empty() {
            for id in &ready {
                e.resume_task(*id, &[]);
            }
            return;
        }
        assert!(Instant::now() < deadline, "no answer came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn records_cross_both_ways_and_their_methods_run() {
    let mut e = engine(
        "let items = signal([{ id: 1, name: \"tea\", price: 4.0 }, { id: 2, name: \"bun\", price: 2.5 }]);\n\
         fn best(): string { let p = shop.cheapest(items); if p == none { return \"\"; } return p.name; }\n\
         fn deal(): float { let p = shop.cheapest(items); if p == none { return 0.0; } return p.discounted(0.2); }\n",
    );
    assert_eq!(show(&mut e, "best()"), "bun");
    assert_eq!(show(&mut e, "deal()"), "2");
    // In a binding, whose own expressions are not typed, the method is found
    // by the record it is called on.
    assert_eq!(show(&mut e, "shop.cheapest(items).discounted(0.5)"), "1.25");
}

#[test]
fn a_resource_is_held_in_state_and_keeps_its_own() {
    let mut e = engine(
        "let cart = signal(shop.openCart());\n\
         let n = signal(0);\n\
         fn add(id: int) { n = cart.add(id); }\n",
    );
    e.run_handler("add(7)");
    e.run_handler("add(8)");
    assert_eq!(show(&mut e, "n"), "2");
    // The same cart, read twice, is one resource.
    assert_eq!(show(&mut e, "cart == cart"), "true");
}

#[test]
fn an_int_that_does_not_fit_throws_overflow() {
    let mut e = engine(
        "let kind = signal(\"\");\n\
         fn go() { try { shop.big(); } catch e { kind = e.kind; } }\n\
         fn small() { try { shop.byte(300); } catch e { kind = e.kind + \": \" + e.message; } }\n",
    );
    e.run_handler("go()");
    assert_eq!(show(&mut e, "kind"), "overflow");
    e.run_handler("small()");
    assert_eq!(show(&mut e, "kind"), "overflow: 300 does not fit in u8");
}

#[test]
fn an_async_export_is_awaited_off_the_ui_thread() {
    let mut e = engine(
        "let status = signal(\"\");\n\
         async fn load(id: int) { status = \"loading\"; status = await shop.lookup(id); }\n",
    );
    e.run_handler("load(3)");
    assert_eq!(show(&mut e, "status"), "loading");
    settle(&mut e);
    assert_eq!(show(&mut e, "status"), "product 3");
}

#[test]
fn an_async_method_s_rust_error_is_caught_with_its_kind() {
    let mut e = engine(
        "let cart = signal(shop.openCart());\n\
         let out = signal(\"\");\n\
         async fn pay() { try { out = await cart.checkout(); } catch e { out = e.kind; } }\n",
    );
    e.run_handler("pay()");
    settle(&mut e);
    assert_eq!(show(&mut e, "out"), "Error");
    e.run_handler("cart.add(1)");
    e.run_handler("pay()");
    settle(&mut e);
    assert_eq!(show(&mut e, "out"), "1 items");
}

/// A Rust struct comes back a record in the order its fields are declared
/// (step 10.5.4 of `docs/archive/language-build-log.md`), as a Rux record type's does.
#[test]
fn a_rust_struct_keeps_its_declared_order() {
    let mut e = engine("fn here(): string { let s = shop.spot(); `${s} ${keys(s)} ${s.x}` }
");
    assert_eq!(show(&mut e, "here()"), "y: 2, x: 1 y, x 1");
}

/// A resource's method keeps its name beside a script `fn` of the same name
/// (Mava's MS-008): `cart.add(id)` is the cart's, `add()` is the script's, and
/// neither is reported against the other's arity. A method of that name on a
/// script value still is.
#[test]
fn a_resource_method_wins_over_a_script_fn_of_its_name() {
    let mut e = engine(
        "let cart = signal(shop.openCart());\n\
         let word = signal(\"a\");\n\
         let n = signal(0);\n\
         fn add(): string { return \"script\"; }\n\
         fn ring(id: int) { n = cart.add(id); }\n\
         fn wrong() { word.add(); }\n",
    );
    let problems: Vec<String> = e.unknown_calls_in_functions(usize::MAX).into_iter().map(|(p, _)| p.describe()).collect();
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains("calls `add` with 1 argument"), "{problems:#?}");
    assert!(e.unknown_calls("cart.add(3)").is_empty());
    e.run_handler("ring(7)");
    e.run_handler("ring(8)");
    assert_eq!(show(&mut e, "n"), "2");
    assert_eq!(show(&mut e, "add()"), "script");
}

/// The same where the receiver's type is not known until it runs, as in a
/// handler's own expressions, even when the script `fn` takes the receiver
/// and the arguments: the resource's method is still the one called.
#[test]
fn an_untyped_call_takes_the_resource_method_too() {
    let mut e = engine(
        "let cart = signal(shop.openCart());\n\
         fn add(c: any, id: int): string { return \"script\"; }\n",
    );
    assert_eq!(show(&mut e, "cart.add(4)"), "1");
    assert_eq!(show(&mut e, "cart.add(5)"), "2");
    assert_eq!(show(&mut e, "add(cart, 1)"), "script");
}

// ----- Grants narrower than a module ---------------------------------------

fn engine_granted(src: &str, grant: &str) -> Engine {
    install();
    let alias = link::Alias { local: "shop".into(), target: link::Target::Module("native/nt_shop".into()), line: 1 };
    let mut b = Builder::new();
    b.interpreted().aliases(vec![alias]).sandbox(rux_script::Sandbox::new().grant(grant));
    b.build(src).unwrap_or_else(|e| panic!("{src}\n{e:?}"))
}

#[test]
fn a_grant_for_one_function_runs_that_function_and_refuses_the_others() {
    let src = "let said = signal(\"\");\n\
               fn one() { said = shop.spot().x; }\n\
               fn two() { try { shop.byte(1); said = \"ran\"; } catch e { said = e.message; } }\n";
    let mut e = engine_granted(src, "native::nt_shop.spot");
    e.run_handler("one()");
    assert_eq!(show(&mut e, "said"), "1");
    e.run_handler("two()");
    let said = show(&mut e, "said");
    assert!(said.contains("native::nt_shop.byte") && said.contains("native::nt_shop.spot"), "{said}");
    // The whole module still runs everything in it.
    let mut e = engine_granted(src, "native::nt_shop");
    e.run_handler("two()");
    assert_eq!(show(&mut e, "said"), "ran");
}

#[test]
fn an_awaited_export_is_held_to_the_same_grant() {
    let src = "let status = signal(\"\");\n\
               async fn load(id: int) { try { status = await shop.lookup(id); } catch e { status = e.message; } }\n";
    let mut e = engine_granted(src, "native::nt_shop.spot");
    e.run_handler("load(3)");
    settle_or_not(&mut e);
    let said = show(&mut e, "status");
    assert!(said.contains("native::nt_shop.lookup"), "{said}");
    let mut e = engine_granted(src, "native::nt_shop.lookup");
    e.run_handler("load(3)");
    settle(&mut e);
    assert_eq!(show(&mut e, "status"), "product 3");
}

/// A refused call fails at once, with no answer to wait for.
fn settle_or_not(e: &mut Engine) {
    for id in e.collect_answers() {
        e.resume_task(id, &[]);
    }
}

#[test]
fn the_checker_reports_a_function_the_grant_leaves_out_at_its_line() {
    let src = "let said = signal(0);\n\
               fn one() { said = shop.spot().x; }\n\
               fn two() { shop.byte(1); }\n";
    let findings = |grant: &str| {
        let e = engine_granted(src, grant);
        e.check_types(&e.linked_context(&Default::default()))
    };
    let narrow = findings("native::nt_shop.spot");
    let errors: Vec<_> = narrow.iter().filter(|f| f.is_error).collect();
    assert_eq!(errors.len(), 1, "{narrow:#?}");
    assert!(errors[0].message.contains("nt_shop.byte"), "{}", errors[0].message);
    assert_eq!(errors[0].line, Some(3));
    assert!(findings("native::nt_shop").iter().all(|f| !f.is_error), "a whole-module grant is clean");
}
