use super::*;

pub(super) fn reported(report: contracts::message::ResultReport) -> Reported {
    Reported {
        id: report.report,
        attempt: report.attempt,
        result: report.request.result.to_string(),
    }
}

impl Reader {
    pub(crate) fn with_messages(mut self, messages: Option<Arc<messages::Messages>>) -> Self {
        self.messages = messages;
        self
    }

    pub(super) fn last_report(&self, child: &str) -> Result<Option<Reported>, messages::Error> {
        let Some(messages) = &self.messages else {
            return Ok(None);
        };
        Ok(messages.result_reports(child)?.pop().map(reported))
    }
}
