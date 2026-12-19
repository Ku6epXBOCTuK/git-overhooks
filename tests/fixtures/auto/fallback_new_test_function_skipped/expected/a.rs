fn run() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old() {
        assert!(run() == ());
    }
}
