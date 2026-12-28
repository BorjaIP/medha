use super::Stop;

#[derive(Clone, Copy, Default)]
pub(super) struct Failures {
    consecutive: usize,
    longest: usize,
}

impl Failures {
    pub fn record(&mut self, phase: &str) {
        match phase {
            "reviewed" => self.consecutive = 0,
            "blocked" => {
                self.consecutive += 1;
                self.longest = self.longest.max(self.consecutive);
            }
            _ => {}
        }
    }

    pub fn stop(self, limit: usize) -> Option<Stop> {
        (self.longest >= limit).then_some(Stop::Failures(limit))
    }
}
