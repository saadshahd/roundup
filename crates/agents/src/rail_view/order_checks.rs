use super::*;

pub(crate) fn valid_explicit_order(order: Order) -> Result<Order, RpcError> {
    order
        .validate_explicit()
        .map_err(|message| RpcError::new(code::INVALID_PARAMS, message))?;
    Ok(order.cut_title())
}

pub(crate) fn valid_order(order: &Order) -> Result<(), RpcError> {
    order
        .validate()
        .map_err(|message| RpcError::new(code::INVALID_PARAMS, message))
}

pub(crate) fn visibility_reason(node: &RailNode) -> Option<&'static str> {
    visibility_protection(node.status().map(|s| s.kind))
}

pub(crate) fn visibility_protection(kind: Option<Kind>) -> Option<&'static str> {
    match kind {
        Some(Kind::NeedsYou) => Some("native attention is active"),
        Some(Kind::Error) => Some("error is active"),
        _ => None,
    }
}
