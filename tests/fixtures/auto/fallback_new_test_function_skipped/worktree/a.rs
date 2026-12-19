fn run() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old() {
        assert!(run() == ());
    }

    #[test]
    fn added() {
        assert_eq!(1, 1);
    }
}
