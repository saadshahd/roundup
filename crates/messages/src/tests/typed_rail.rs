use super::*;

struct Typed(Vec<RailNode>);

impl agents::RailRead for Typed {
    fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
        Ok(self.0.clone())
    }
}

/// Once the Daemon hands Messages the Rail, a Rail read never calls the agents module's `rail.tree`.
#[tokio::test]
async fn dod_a_handed_rail_is_read_typed() {
    let dir = tempfile::tempdir().unwrap();
    let module = FakeRail::new(vec![agent_node("module", Kind::Idle)]);
    let messages = Messages::open_with(
        dir.path(),
        Bus::new(),
        module,
        Env::system(Arc::new(Touches::in_memory().unwrap())),
    )
    .unwrap();
    messages.set_rail(Arc::new(Typed(vec![agent_node("typed", Kind::Idle)])));
    let nodes = load_rail_nodes(&messages.inner).await.unwrap();
    assert_eq!(
        nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        ["typed"]
    );
}
