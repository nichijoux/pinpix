use super::*;
use crate::settings::Profile;
use std::collections::HashMap;

/// Display state deliberately excludes the URL and credential.
#[derive(Default, Clone)]
pub struct List {
    pub loading: bool,
    pub fetched: bool,
    pub models: Vec<String>,
    pub error: String,
}
struct Entry {
    url: String,
    key: String,
    state: List,
    serial: u64,
    token: Cancel,
}
impl Entry {
    fn matches(&self, p: &Profile) -> bool {
        p.config.base_url == self.url && p.config.api_key == self.key
    }
}
impl Drop for Entry {
    fn drop(&mut self) {
        self.token.cancel()
    }
}
pub struct Request {
    cfg: Provider,
    id: String,
    serial: u64,
    token: Cancel,
}
impl Request {
    pub fn execute(&self) -> Result<Vec<String>> {
        list(&self.cfg, &self.token)
    }
}

#[derive(Default)]
pub struct Catalog {
    entries: HashMap<String, Entry>,
    serial: u64,
}
impl Catalog {
    pub fn get(&self, p: &Profile) -> Option<&List> {
        self.entries
            .get(&p.id)
            .filter(|e| e.matches(p))
            .map(|e| &e.state)
    }
    pub fn forget(&mut self, id: &str) {
        self.entries.remove(id);
    }
    pub fn begin(&mut self, p: &Profile) -> Option<Request> {
        if self.get(p).is_some_and(|l| l.loading) {
            return None;
        }
        let mut state = self.get(p).cloned().unwrap_or_default();
        state.loading = true;
        state.error.clear();
        self.serial += 1;
        let serial = self.serial;
        let token = Cancel::default();
        self.entries.insert(
            p.id.clone(),
            Entry {
                url: p.config.base_url.clone(),
                key: p.config.api_key.clone(),
                token: token.clone(),
                serial,
                state,
            },
        );
        Some(Request {
            cfg: p.config.clone(),
            id: p.id.clone(),
            serial,
            token,
        })
    }
    pub fn finish(&mut self, req: Request, result: Result<Vec<String>>) {
        let Some(slot) = self
            .entries
            .get_mut(&req.id)
            .filter(|e| e.serial == req.serial)
        else {
            return;
        };
        slot.state.loading = false;
        match result {
            Ok(models) => {
                slot.state.fetched = true;
                slot.state.models = models
            }
            Err(e) => slot.state.error = format!("{e:#}"),
        }
    }
}
