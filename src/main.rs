fn main() {
    if let Err(e) = ichos::standalone::run::<kodon::Kodon>() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
