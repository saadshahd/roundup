use std::sync::Arc;

use contracts::Actor;
use rpc::RpcError;
use serde_json::Value;

use super::Reader;

impl Reader {
    pub(crate) fn with_rail(self, rail: Arc<dyn agents::RailRead>) -> Self {
        Self {
            rail: Some(rail),
            ..self
        }
    }

    pub(crate) async fn rail(&self) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
        if let Some(rail) = &self.rail {
            return rail.settled_tree();
        }
        self.call("rail", "rail.tree", Value::Null, Actor::daemon())
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use async_trait::async_trait;
    use rpc::{Bus, Ctx, Module};
    use serde_json::json;

    use super::*;

    struct Rail(Vec<contracts::agent::RailNode>);

    #[async_trait]
    impl Module for Rail {
        fn namespaces(&self) -> &'static [&'static str] {
            &["rail"]
        }

        async fn call(&self, _: &Ctx, _: &str, _: Value) -> Result<Value, RpcError> {
            rpc::reply(&self.0)
        }
    }

    impl agents::RailRead for Rail {
        fn tree(&self) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
            Ok(self.0.clone())
        }
    }

    fn rail_nodes(count: usize) -> Vec<contracts::agent::RailNode> {
        (0..count)
            .map(|id| {
                serde_json::from_value(json!({
                    "id": id.to_string(), "kind": "agent", "name": format!("Agent {id}"),
                    "parent": (id / 8).to_string(), "order": id,
                    "status": {"kind": "working", "label": "working", "since": 1, "finished": "0"},
                    "can_resume": false, "can_make_workstream": false, "can_save_as_mode": false,
                    "yolo": false, "stray": [],
                }))
                .unwrap()
            })
            .collect()
    }

    #[tokio::test]
    async fn rr1_the_typed_rail_read_equals_the_module_read() {
        let rail = Arc::new(Rail(rail_nodes(40)));
        let modules = HashMap::from([("rail", rail.clone() as Arc<dyn Module>)]);
        let through_module = Reader::new(&modules, Bus::new(), touches(), None, String::new());
        let typed = through_module.clone().with_rail(rail.clone());
        assert_eq!(
            serde_json::to_value(typed.rail().await.unwrap()).unwrap(),
            serde_json::to_value(through_module.rail().await.unwrap()).unwrap()
        );
    }

    #[tokio::test]
    #[ignore = "timing"]
    async fn rr1_timing_rail_read() {
        for count in [100, 1000] {
            let rail = Arc::new(Rail(rail_nodes(count)));
            let modules = HashMap::from([("rail", rail.clone() as Arc<dyn Module>)]);
            let through_module = Reader::new(&modules, Bus::new(), touches(), None, String::new());
            let typed = through_module.clone().with_rail(rail);
            let mut took = Vec::new();
            for (name, reader) in [("module", &through_module), ("typed", &typed)] {
                let started = std::time::Instant::now();
                for _ in 0..200 {
                    std::hint::black_box(reader.rail().await.unwrap());
                }
                let each = started.elapsed() / 200;
                println!("rail={count} {name}={each:?}");
                took.push(each);
            }
            assert!(took[1] * 5 < took[0], "rail={count}: {took:?}");
        }
    }

    fn touches() -> Arc<provenance::Touches> {
        Arc::new(provenance::Touches::in_memory().unwrap())
    }
}
