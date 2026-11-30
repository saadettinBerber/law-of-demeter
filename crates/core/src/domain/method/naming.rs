const FACTORY_WORDS: [&str; 5] = ["create", "new", "of", "from", "build"];

const QUERY_WORDS: [&str; 3] = ["find", "load", "fetch"];

const REPOSITORY_QUERY_WORDS: [&str; 1] = ["get"];

const REPOSITORY_SUFFIX: &str = "Repository";

pub(super) fn is_factory_method(name: &str) -> bool {
    starts_with_word(name, &FACTORY_WORDS)
}

pub(super) fn is_repository_query(name: &str) -> bool {
    starts_with_word(name, &QUERY_WORDS)
}

pub(super) fn is_query_on_repository(owner: &str, name: &str) -> bool {
    owner.ends_with(REPOSITORY_SUFFIX) && starts_with_word(name, &REPOSITORY_QUERY_WORDS)
}

fn starts_with_word(name: &str, words: &[&str]) -> bool {
    words.iter().any(|word| {
        name.strip_prefix(word)
            .is_some_and(|rest| !rest.starts_with(char::is_lowercase))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_create_a_new_object_are_factory_methods() {
        let names = [
            "create",
            "createOrder",
            "of",
            "ofNullable",
            "from",
            "fromJson",
            "build",
            "newInstance",
        ];

        let factories: Vec<_> = names.iter().map(|name| is_factory_method(name)).collect();

        assert_eq!(factories, vec![true; names.len()]);
    }

    #[test]
    fn names_that_only_start_with_a_factory_word_are_not_factory_methods() {
        let names = [
            "offer", "creator", "created", "rebuild", "fromage", "getId", "newest",
        ];

        let factories: Vec<_> = names.iter().map(|name| is_factory_method(name)).collect();

        assert_eq!(factories, vec![false; names.len()]);
    }

    #[test]
    fn names_that_look_an_object_up_are_repository_queries() {
        let names = [
            "find",
            "findById",
            "findAll",
            "load",
            "loadAll",
            "fetchOrder",
        ];

        let queries: Vec<_> = names.iter().map(|name| is_repository_query(name)).collect();

        assert_eq!(queries, vec![true; names.len()]);
    }

    #[test]
    fn names_that_only_start_with_a_query_word_are_not_repository_queries() {
        let names = ["finder", "loader", "fetched", "getById", "create"];

        let queries: Vec<_> = names.iter().map(|name| is_repository_query(name)).collect();

        assert_eq!(queries, vec![false; names.len()]);
    }

    #[test]
    fn a_get_call_is_a_query_only_on_a_type_named_repository() {
        let on_repository = is_query_on_repository("shop.OrderRepository", "getById");
        let on_other_type = is_query_on_repository("shop.OrderBook", "getById");
        let other_word_on_repository = is_query_on_repository("shop.OrderRepository", "getter");

        assert_eq!(
            (on_repository, on_other_type, other_word_on_repository),
            (true, false, false)
        );
    }
}
