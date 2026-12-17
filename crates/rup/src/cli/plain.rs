use serde_json::Value;

use super::line;

pub(super) fn terminal(method: &str, result: &Value) {
    match method {
        "terminal.read" => {
            print!("{}", result["text"].as_str().unwrap_or_default());
            eprintln!("next: {}", result["next"]);
            if let Some(before) = result.get("truncated_before") {
                eprintln!("truncated_before: {before}");
            }
            if result["truncated"] == true {
                eprintln!("truncated");
            }
        }
        "terminal.screen" => {
            for row in result["lines"].as_array().into_iter().flatten() {
                println!("{}", line(row));
            }
            eprintln!("next: {}", result["offset"]);
            if result["truncated"] == true {
                eprintln!("truncated");
            }
        }
        "terminal.search" => {
            for found in result["matches"].as_array().into_iter().flatten() {
                println!("{}: {}", found["offset"], line(&found["text"]));
            }
            eprintln!("next: {}", result["next"]);
            if result["truncated"] == true {
                eprintln!("truncated");
            }
        }
        _ => {}
    }
}
