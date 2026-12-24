//! `cargo run --release --example compare -- <file>`: checks a corpus from `scripts/golden.ts --out`.

#[path = "../tests/corpus/mod.rs"]
mod corpus;

fn main() {
    let path = std::env::args().nth(1).expect("a corpus file");
    let (count, differences) = corpus::compare(&std::fs::read_to_string(path).unwrap());
    differences.iter().take(10).for_each(|d| println!("{d}"));
    println!("{count} records, {} differences", differences.len());
    std::process::exit(i32::from(!differences.is_empty()));
}
