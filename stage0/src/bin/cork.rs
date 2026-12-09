fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = obselete::cli::run_with_tool("cork", &args);
    if code != 0 {
        std::process::exit(code);
    }
}
