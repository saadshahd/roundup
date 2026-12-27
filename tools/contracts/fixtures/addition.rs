use super::*;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use serde_json::json;

/// Each method `test_addition.py` declares, and whether an ordinary Agent and a Door are offered its tool.
const PROBES: [(&str, bool, bool); 3] =
    [("contractProbe", true, true), ("contractProbeDoor", false, true), ("contractProbeNoTool", false, false)];

#[tokio::test]
async fn c4_one_declaration_reaches_every_surface() {
    let project = crate::start_daemon();
    let socket = project.socket.clone();
    let actor = Actor { kind: ActorKind::Agent, id: "fixture-agent".into(), parent: None };
    let direct = rpc::Client::connect(&socket).await.unwrap();
    direct.request("daemon.identify", json!({"actor": actor.clone()})).await.unwrap();
    let removed = std::env::var_os("C4_REMOVED").is_some();
    for (name, agent, door) in PROBES {
        let method = format!("project.{name}");
        let no_tool = !agent && !door;
        assert_eq!(contracts::methods::method_names().iter().filter(|name| **name == method).count(), usize::from(!removed));
        let result = direct.request(&method, json!({"id": 41})).await;
        if removed {
            assert_eq!(result.unwrap_err().code, rpc::code::METHOD_NOT_FOUND);
        } else {
            assert_eq!(result.unwrap(), json!({"id": 42}));
        }
        let metadata = contracts::methods::metadata().into_iter().find(|m| m.name == method);
        if removed {
            assert!(metadata.is_none());
            let described = direct.request("api.describe", json!({"method": method})).await;
            assert_eq!(described.unwrap_err().code, rpc::code::METHOD_NOT_FOUND);
        } else {
            let described = direct.request("api.describe", json!({"method": method})).await.unwrap();
            assert_eq!(described["description"], "A harmless contract fixture.");
            let disposition = metadata.unwrap().perf;
            if no_tool {
                assert!(matches!(disposition, contracts::methods::PerfDisposition::OffPath("Fixture outside workload")));
            } else {
                assert!(matches!(disposition, contracts::methods::PerfDisposition::Measured(&["ping_p95_ms"])));
            }
        }
        let mut delivered = usize::from(!removed);
        for (offers, offered, id, expected) in [(tools(false), agent, 51, json!({"id":52})), (door_tools(), door, 61, json!({"id":62}))] {
            let allowed = !removed && offered;
            assert_eq!(offers.iter().filter(|offer| offer.method == method).count(), usize::from(allowed));
            let (client, transport) = tokio::io::duplex(65536);
            let shim = Shim { socket: socket.clone(), actor: actor.clone(), tools: offers, channel: None };
            let service = tokio::spawn(async move { shim.serve(transport).await.unwrap().waiting().await });
            let client = ().serve(client).await.unwrap();
            let tool = CallToolRequestParams::new(format!("project_{name}"));
            let outcome = client.call_tool(tool.with_arguments(JsonObject::from_iter([("id".into(), id.into())]))).await;
            if allowed {
                let result: CallToolResult = outcome.unwrap();
                let value: Value = serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap();
                assert_eq!(value, expected);
                delivered += 1;
            } else {
                assert!(outcome.is_err());
            }
            let history = direct.request("provenance.history", json!({"item": format!("c4:{name}")})).await.unwrap();
            assert_eq!(history.as_array().unwrap().len(), delivered, "a non-offered call must never reach the live handler");
            client.cancel().await.unwrap();
            service.abort();
        }
    }
    drop(direct);
    project.daemon.abort();
}
