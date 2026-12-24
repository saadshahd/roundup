use super::*;

impl Rail {
    pub(crate) fn keep_pr_needs(
        &mut self,
        needs: std::collections::BTreeMap<String, (contracts::agent::PrNeed, u32)>,
    ) -> bool {
        let changed = needs != self.pr_needs;
        self.pr_needs = needs;
        changed
    }
}
