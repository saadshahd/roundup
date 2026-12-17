use serde_json::Value;

/// HD8493c: the rows of `daemon.busy`, busiest first, ties by name.
pub(super) fn busy_rows(result: &Value) -> Vec<&Value> {
    let mut rows: Vec<&Value> = result.as_array().into_iter().flatten().collect();
    fn key(row: &Value) -> (f64, &str) {
        (
            row["wall_ms"].as_f64().unwrap_or_default(),
            row["name"].as_str().unwrap_or_default(),
        )
    }
    rows.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1))
    });
    rows
}

/// HD8493c: `rup busy`: one row per method or pass, busiest first, or the same rows as JSON.
pub fn print_busy(result: &Value, json: bool) {
    if json {
        println!(
            "{}",
            Value::from_iter(busy_rows(result).into_iter().cloned())
        );
        return;
    }
    print!("{}", busy_table(result));
}

/// HD8493g: the text table; its time column says it is wall-clock, waits included.
pub(super) fn busy_table(result: &Value) -> String {
    let mut table = format!(
        "{:>12}  {:>12}  {:>8}  {:8}  name\n",
        "wall ms", "cpu ms", "calls", "kind"
    );
    for row in busy_rows(result) {
        table += &format!(
            "{:>12.3}  {:>12.3}  {:>8}  {:8}  {}\n",
            row["wall_ms"].as_f64().unwrap_or_default(),
            row["cpu_ms"].as_f64().unwrap_or_default(),
            row["calls"],
            row["kind"].as_str().unwrap_or_default(),
            row["name"].as_str().unwrap_or_default()
        );
    }
    table
}

#[cfg(test)]
mod tests {
    use super::{busy_rows, busy_table};
    use serde_json::json;

    #[test]
    fn hd8493c_rup_busy_sorts_by_busy_ms() {
        let reply = json!([
            {"name": "b", "kind": "method", "calls": 1, "wall_ms": 2.0, "cpu_ms": 1.0},
            {"name": "push_once", "kind": "pass", "calls": 9, "wall_ms": 40.5, "cpu_ms": 3.0},
            {"name": "a", "kind": "method", "calls": 4, "wall_ms": 2.0, "cpu_ms": 1.0},
        ]);
        let names: Vec<_> = busy_rows(&reply)
            .iter()
            .map(|row| row["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["push_once", "a", "b"]);
    }

    #[test]
    fn cb8787c_rup_busy_prints_cpu_ms_beside_wall_ms() {
        let reply =
            json!([{"name": "x", "kind": "method", "calls": 1, "wall_ms": 2.0, "cpu_ms": 1.5}]);
        let table = busy_table(&reply);
        let mut lines = table.lines();
        let header: Vec<_> = lines.next().unwrap().split_whitespace().take(4).collect();
        assert_eq!(header, ["wall", "ms", "cpu", "ms"]);
        let row: Vec<_> = lines.next().unwrap().split_whitespace().take(2).collect();
        assert_eq!(row, ["2.000", "1.500"]);
    }

    #[test]
    fn fc8936a_rup_busy_prints_the_thread_kind() {
        let reply = json!([
            {"name": "worker", "kind": "runtime", "calls": 2, "wall_ms": 0.0, "cpu_ms": 700.0},
            {"name": "child", "kind": "child", "calls": 0, "wall_ms": 0.0, "cpu_ms": 100.0},
        ]);
        let table = busy_table(&reply);

        let kinds: Vec<_> = table
            .lines()
            .skip(1)
            .map(|line| line.split_whitespace().nth(3).unwrap())
            .collect();

        assert_eq!(kinds, ["child", "runtime"]);
    }

    #[test]
    fn sp8684g_rup_busy_labels_wall_time() {
        let reply =
            json!([{"name": "x", "kind": "method", "calls": 1, "wall_ms": 2.0, "cpu_ms": 1.0}]);
        let table = busy_table(&reply);
        let header = table.lines().next().unwrap();
        assert!(
            header.contains("wall ms") && !header.contains("busy"),
            "{header}"
        );
    }
}
