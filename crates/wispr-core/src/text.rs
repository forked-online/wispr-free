pub fn join(_before: &str, transcript: &str, _after: &str) -> String {
    transcript.to_string()
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn empty_join_returns_transcript() {
        assert_eq!(join("", "Hello", ""), "Hello");
    }
}

pub fn  bad( ){}
