use parking_lot::Mutex;
use std::collections::HashMap;
use tooly_core::Result;
use tooly_core::traits::{WmiRow, WmiService, WmiValue};

pub type WmiMethodCall = (String, String, String, HashMap<String, WmiValue>);

#[derive(Default)]
pub struct FakeWmi {
    query_responses: Mutex<Vec<(String, Vec<WmiRow>)>>,
    method_calls: Mutex<Vec<WmiMethodCall>>,
    method_return_code: Mutex<i32>,
}

impl FakeWmi {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_query_response(&self, wql_contains: &str, rows: Vec<WmiRow>) {
        self.query_responses
            .lock()
            .push((wql_contains.to_ascii_lowercase(), rows));
    }

    pub fn set_method_return_code(&self, code: i32) {
        *self.method_return_code.lock() = code;
    }

    pub fn method_calls(&self) -> Vec<WmiMethodCall> {
        self.method_calls.lock().clone()
    }
}

impl WmiService for FakeWmi {
    fn query(&self, wql: &str, _namespace: &str) -> Result<Vec<WmiRow>> {
        let lower = wql.to_ascii_lowercase();
        let responses = self.query_responses.lock();
        for (pattern, rows) in responses.iter().rev() {
            if lower.contains(pattern) {
                return Ok(rows.clone());
            }
        }
        Ok(Vec::new())
    }

    fn execute_method(
        &self,
        object_path: &str,
        class_name: &str,
        method_name: &str,
        in_params: &HashMap<String, WmiValue>,
        _namespace: &str,
    ) -> Result<i32> {
        self.method_calls.lock().push((
            object_path.to_string(),
            class_name.to_string(),
            method_name.to_string(),
            in_params.clone(),
        ));
        Ok(*self.method_return_code.lock())
    }
}
