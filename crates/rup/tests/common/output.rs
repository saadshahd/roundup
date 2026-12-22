use std::process::Output;

pub fn out(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

pub fn err(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[allow(dead_code)]
pub fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}
