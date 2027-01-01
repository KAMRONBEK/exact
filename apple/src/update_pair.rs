use exact_js_ibex::IbexAppCarrier;
use exact_plan::collection::{Admission, CollectionPlan};
use exact_plan::Plan;

pub(super) fn check<
    const COLLECTION: bool,
    const HTTP: bool,
    const SECRETS: bool,
    const DIRECT: bool,
>(
    bytes: &[u8],
    ibc: &[u8],
    native: &[u8],
) -> Result<(), String> {
    let plan = if COLLECTION {
        CollectionPlan::decode_with_account(bytes, Admission::Open, CollectionPlan::decode_extended)
            .map(CollectionPlan::into_plan)
            .map_err(|e| e.to_string())?
    } else {
        Plan::decode(bytes).map_err(|e| e.to_string())?
    };
    let mut compiled = Vec::new();
    if !native.is_empty() {
        let names = std::str::from_utf8(native).map_err(|e| e.to_string())?;
        let names = names
            .split_ascii_whitespace()
            .collect::<std::collections::BTreeSet<_>>();
        compiled.extend(
            plan.app_sources()
                .map(|row| plan.str(row.name))
                .filter(|name| names.contains(name))
                .map(String::from),
        );
    }
    IbexAppCarrier::verify_update_pair::<HTTP, SECRETS, DIRECT>(plan, ibc, &compiled)
}
