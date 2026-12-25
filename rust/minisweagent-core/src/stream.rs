/// Receives streaming lifecycle callbacks from the agent loop.
pub trait StreamSink: Send {
    fn on_start(&mut self) {}
    fn on_token(&mut self, token: &str);
    fn on_end(&mut self) {}
}

impl<F> StreamSink for F
where
    F: FnMut(&str) + Send,
{
    fn on_token(&mut self, token: &str) {
        self(token);
    }
}
