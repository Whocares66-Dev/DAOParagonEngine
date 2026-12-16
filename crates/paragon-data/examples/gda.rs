//! A table's rows with the named columns: `cargo run -p paragon-data --example gda -- rewards.gda Copper Silver Gold XP`
//! (a QA aid; with a last argument `row=<id>` only that row).
use paragon_assets::Index;
use paragon_formats::gda::{Table, hash};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let only: Option<i32> = args
        .iter()
        .position(|a| a.starts_with("row="))
        .map(|i| args.remove(i)[4..].parse().expect("a row id"));
    let name = args.remove(0);
    let game = paragon_assets::game_install();
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    let table = Table::parse(index.read(&name).unwrap()).unwrap();
    let id = table.find_column(hash("ID"));
    println!("{} rows, {} columns", table.row_count(), table.column_count());
    for row in 0..table.row_count() {
        let row_id = id.and_then(|c| table.int(row, c)).unwrap_or(row as i32);
        if only.is_some_and(|o| o != row_id) {
            continue;
        }
        let mut line = format!("{row_id}");
        for column in &args {
            let Some(c) = table.find_column(hash(column)) else {
                line.push_str(&format!(" {column}=<none>"));
                continue;
            };
            line.push_str(&format!(" {column}={:?}", table.cell(row, c)));
        }
        println!("{line}");
    }
}
