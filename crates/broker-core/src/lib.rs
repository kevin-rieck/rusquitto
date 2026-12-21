use std::{collections::HashMap, sync::Arc};

#[derive(Debug, PartialEq)]
pub struct TopicName(String);

#[derive(Debug, PartialEq)]
pub struct TopicNameError;

#[derive(Debug, PartialEq)]
pub struct UnknownSession;

#[derive(Debug, PartialEq)]
pub struct TopicFilter(String);

#[derive(Debug, PartialEq)]
pub struct TopicFilterError;

#[derive(Debug, PartialEq, Eq, Clone, Copy, PartialOrd, Ord)]
pub struct SessionId(u64);

#[derive(Debug, PartialEq, Default)]
pub struct TopicIndex {
    root: Node,
}

#[derive(Default, Debug, PartialEq)]
struct Node {
    children: HashMap<String, Node>,
    ids: Vec<SessionId>,
}

#[derive(Debug, Default)]
pub struct RoutingShard {
    registered_sessions: Vec<SessionId>,
    next_id: u64,
    topic_index: TopicIndex,
}

#[derive(Debug)]
pub struct Publication {
    pub topic: TopicName,
    pub payload: Vec<u8>,
}

#[derive(Debug)]
pub struct Delivery {
    pub recipient: SessionId,
    pub publication: Arc<Publication>,
}

impl TryFrom<&str> for TopicName {
    type Error = TopicNameError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        if value.is_empty() || value.contains('+') || value.contains('#') || value.contains('\0') {
            return Err(TopicNameError);
        }
        if value.len() > 65_535 {
            return Err(TopicNameError);
        }
        let topic_name = TopicName(value.to_owned());
        Ok(topic_name)
    }
}

impl TryFrom<&str> for TopicFilter {
    type Error = TopicFilterError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        if value.is_empty() {
            return Err(TopicFilterError);
        }
        if value.contains('\0') {
            return Err(TopicFilterError);
        }
        if value.len() > 65_535 {
            return Err(TopicFilterError);
        }
        let mut levels = value.split('/').peekable();

        while let Some(level) = levels.next() {
            if level.contains('+') && level != "+" {
                return Err(TopicFilterError);
            }

            if level.contains('#') && (level != "#" || levels.peek().is_some()) {
                return Err(TopicFilterError);
            }
        }
        Ok(Self(value.to_owned()))
    }
}

impl TopicFilter {
    pub fn matches(&self, name: &TopicName) -> bool {
        if name.0.starts_with('$') && (self.0.starts_with('+') || self.0.starts_with('#')) {
            return false;
        }
        let mut topic_levels = name.0.split('/');
        let mut filter_levels = self.0.split('/');

        loop {
            let next_filter_level = filter_levels.next();
            let next_topic_level = topic_levels.next();

            match (next_filter_level, next_topic_level) {
                (Some(filter), Some(topic)) => {
                    if filter == "#" {
                        return true;
                    }
                    if filter == topic || filter == "+" {
                        continue;
                    }
                    return false;
                }
                (Some(filter), None) => {
                    if filter == "#" {
                        return true;
                    }
                    return false;
                }
                (None, Some(_)) => return false,
                (None, None) => return true,
            }
        }
    }
}

impl TopicIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, session_id: SessionId, filter: TopicFilter) {
        let mut node = &mut self.root;
        for level in filter.0.split('/') {
            node = node.children.entry(level.to_owned()).or_default();
        }
        if !node.ids.contains(&session_id) {
            node.ids.push(session_id);
        }
    }

    pub fn matching(&self, topic: &TopicName) -> Vec<SessionId> {
        fn visit(node: &Node, levels: &[&str], at_root: bool, ids: &mut Vec<SessionId>) {
            if (!at_root || !levels.first().is_some_and(|level| level.starts_with('$')))
                && let Some(child) = node.children.get("#")
            {
                ids.extend(child.ids.iter().copied());
            }

            let Some((level, rest)) = levels.split_first() else {
                ids.extend(node.ids.iter().copied());
                return;
            };

            if let Some(child) = node.children.get(*level) {
                visit(child, rest, false, ids);
            }

            if (!at_root || !level.starts_with('$'))
                && let Some(child) = node.children.get("+")
            {
                visit(child, rest, false, ids);
            }
        }

        let levels: Vec<_> = topic.0.split('/').collect();
        let mut ids = Vec::new();
        visit(&self.root, &levels, true, &mut ids);
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    pub fn remove(&mut self, session_id: SessionId, filter: &TopicFilter) {
        fn prune(node: &mut Node, remaining_levels: &[&str], session_id: SessionId) -> bool {
            match remaining_levels.split_first() {
                None => {
                    node.ids.retain(|id| *id != session_id);
                    node.ids.is_empty() && node.children.is_empty()
                }
                Some((level, rest)) => match node.children.get_mut(*level) {
                    Some(child) => {
                        let needs_pruning = prune(child, rest, session_id);
                        if needs_pruning {
                            node.children.remove(*level);
                        }
                        node.ids.is_empty() && node.children.is_empty()
                    }
                    None => false,
                },
            }
        }
        let levels: Vec<_> = filter.0.split('/').collect();
        prune(&mut self.root, &levels, session_id);
    }

    pub fn clear(&mut self, session_id: SessionId) {
        fn prune(node: &mut Node, session_id: SessionId) -> bool {
            node.ids.retain(|id| *id != session_id);
            node.children
                .retain(|_level, child| !prune(child, session_id));
            node.ids.is_empty() && node.children.is_empty()
        }
        prune(&mut self.root, session_id);
    }
}

impl RoutingShard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_session(&self, session_id: SessionId) -> bool {
        self.registered_sessions.contains(&session_id)
    }

    pub fn open_session(&mut self) -> SessionId {
        let session_id = SessionId(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("session ID space exhausted");
        self.registered_sessions.push(session_id);
        session_id
    }

    pub fn close_session(&mut self, session_id: SessionId) {
        self.registered_sessions
            .retain(|session| *session != session_id);
        self.topic_index.clear(session_id);
    }

    pub fn matching(&self, topic: &TopicName) -> Vec<SessionId> {
        self.topic_index.matching(topic)
    }

    pub fn subscribe(
        &mut self,
        session_id: SessionId,
        filter: TopicFilter,
    ) -> Result<(), UnknownSession> {
        if !self.has_session(session_id) {
            return Err(UnknownSession);
        }
        self.topic_index.insert(session_id, filter);
        Ok(())
    }

    pub fn publish(
        &self,
        sender_id: SessionId,
        publication: Publication,
    ) -> Result<Vec<Delivery>, UnknownSession> {
        if !self.has_session(sender_id) {
            return Err(UnknownSession);
        }
        let recipients = self.matching(&publication.topic);
        let shared_publication = Arc::new(publication);
        let mut deliveries = Vec::with_capacity(recipients.len());
        for recipient in recipients {
            let delivery = Delivery {
                recipient,
                publication: Arc::clone(&shared_publication),
            };
            deliveries.push(delivery);
        }
        Ok(deliveries)
    }

    pub fn session_count(&self) -> usize {
        self.registered_sessions.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::sync::Arc;

    #[test]
    fn valid_topic_name_is_accepted() {
        assert!(TopicName::try_from("sensors/temp").is_ok());
    }

    #[test]
    fn empty_topic_name_is_rejected() {
        assert_eq!(TopicName::try_from(""), Err(TopicNameError));
    }

    #[test]
    fn wildcards_in_topic_names_are_rejected() {
        for value in ["sensors/+", "sensors/#"] {
            assert_eq!(TopicName::try_from(value), Err(TopicNameError));
        }
    }

    #[test]
    fn null_character_in_topic_name_is_rejected() {
        assert_eq!(TopicName::try_from("sensors/\0"), Err(TopicNameError));
    }

    #[test]
    fn exceeding_topic_names_are_rejected() {
        let text = "😀".repeat(16_384);
        assert_eq!(TopicName::try_from(text.as_str()), Err(TopicNameError));
    }

    #[test]
    fn topic_name_at_maximum_byte_length_is_accepted() {
        let text = "a".repeat(65_535);
        assert!(TopicName::try_from(text.as_str()).is_ok());
    }

    #[test]
    fn valid_topic_filter_is_accepted() {
        assert!(TopicFilter::try_from("sensors/+").is_ok());
    }

    #[test]
    fn empty_filter_is_rejected() {
        assert_eq!(TopicFilter::try_from(""), Err(TopicFilterError));
    }

    #[test]
    fn wildcard_must_occupy_whole_level() {
        assert_eq!(
            TopicFilter::try_from("sensors/temp+"),
            Err(TopicFilterError)
        );
    }

    #[test]
    fn hash_wildcard_must_be_final_level() {
        assert_eq!(
            TopicFilter::try_from("sensors/#/temp"),
            Err(TopicFilterError)
        );
    }

    #[test]
    fn hash_wildcard_as_final_level_accepted() {
        assert!(TopicFilter::try_from("sensors/#").is_ok());
    }

    #[test]
    fn topic_filter_rejects_null_character() {
        assert_eq!(TopicFilter::try_from("sensors/\0"), Err(TopicFilterError));
    }

    #[test]
    fn exceeding_topic_filters_are_rejected() {
        let text = "🙄".repeat(16_384);
        assert!(matches!(
            TopicFilter::try_from(text.as_str()),
            Err(TopicFilterError)
        ));
    }

    #[test]
    fn topic_filter_at_maximum_byte_length_is_accepted() {
        let text = "a".repeat(65_535);
        assert!(TopicFilter::try_from(text.as_str()).is_ok());
    }

    #[test]
    fn topic_name_matches_filter() {
        let text = "sensors/temp";
        let topic = TopicName::try_from(text).unwrap();
        let filter = TopicFilter::try_from(text).unwrap();
        assert!(filter.matches(&topic));
    }

    #[test]
    fn topic_matches_plus_wildcard_filter() {
        let topic = TopicName::try_from("sensors/temp").unwrap();
        let filter = TopicFilter::try_from("sensors/+").unwrap();
        assert!(filter.matches(&topic));
    }

    #[test]
    fn topic_does_not_plus_wildcard_if_too_many_levels() {
        let topic = TopicName::try_from("sensors/temp/outside").unwrap();
        let filter = TopicFilter::try_from("sensors/+").unwrap();
        assert!(!filter.matches(&topic));
    }

    #[test]
    fn topic_matches_hash_wildcard() {
        let topic = TopicName::try_from("sensors/outside").unwrap();
        let filter = TopicFilter::try_from("sensors/#").unwrap();
        assert!(filter.matches(&topic));
    }

    #[test]
    fn hash_wildcard_matches_zero_or_more_levels() {
        let topic = TopicName::try_from("sensors").unwrap();
        let filter = TopicFilter::try_from("sensors/#").unwrap();
        assert!(filter.matches(&topic));
    }

    #[test]
    fn plus_wildcard_does_not_match_zero_levels() {
        let topic = TopicName::try_from("sensors").unwrap();
        let filter = TopicFilter::try_from("sensors/+").unwrap();
        assert!(!filter.matches(&topic));
    }

    #[test]
    fn plus_wildcard_matches_empty_topic_level() {
        let topic = TopicName::try_from("sensors/").unwrap();
        let filter = TopicFilter::try_from("sensors/+").unwrap();
        assert!(filter.matches(&topic));
    }

    #[test]
    fn system_topics_not_matched_by_toplevel_wildcard() {
        let topic = TopicName::try_from("$SYS/uptime").unwrap();
        let filter = TopicFilter::try_from("#").unwrap();
        assert!(!filter.matches(&topic));
    }

    #[test]
    fn system_topics_matched_by_wildcard_below_toplevel() {
        let topic = TopicName::try_from("$SYS/uptime").unwrap();
        let filter = TopicFilter::try_from("$SYS/#").unwrap();
        assert!(filter.matches(&topic));
    }

    #[test]
    fn exact_matches_work() {
        let topic = TopicName::try_from("sensors/temp").unwrap();
        let filter = TopicFilter::try_from("sensors/humidity").unwrap();
        assert!(!filter.matches(&topic));
    }

    #[test]
    fn topic_index_returns_correct_session_id() {
        let topic = TopicName::try_from("sensors/temp").unwrap();
        let filter = TopicFilter::try_from("sensors/temp").unwrap();
        let session_id = SessionId(1);
        let mut index = TopicIndex::new();
        index.insert(session_id, filter);
        assert_eq!(index.matching(&topic), vec![session_id]);
    }

    #[test]
    fn matching_topic_returns_session_id() {
        let id = SessionId(1);
        let filter = TopicFilter::try_from("sensors/+").unwrap();
        let topic = TopicName::try_from("sensors/temp").unwrap();
        let mut index = TopicIndex::new();
        index.insert(id, filter);
        assert_eq!(index.matching(&topic), vec![id]);
    }

    #[test]
    fn matching_hash_wildcard_returns_id() {
        let id = SessionId(1);
        let filter = TopicFilter::try_from("sensors/#").unwrap();
        let topic = TopicName::try_from("sensors").unwrap();
        let mut index = TopicIndex::new();
        index.insert(id, filter);
        assert_eq!(index.matching(&topic), vec![id]);
    }

    #[test]
    fn session_id_not_returned_after_removal() {
        let topic = "sensors/temp";
        let filter = "sensors/temp";
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from(filter).unwrap());
        index.insert(SessionId(2), TopicFilter::try_from(filter).unwrap());
        index.remove(SessionId(1), &TopicFilter::try_from(filter).unwrap());
        assert_eq!(
            index.matching(&TopicName::try_from(topic).unwrap()),
            vec![SessionId(2)]
        )
    }

    #[test]
    fn empty_index_paths_reclaimed_after_removal() {
        let filter = "sensors/temp";
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from(filter).unwrap());
        index.remove(SessionId(1), &TopicFilter::try_from(filter).unwrap());
        assert!(index.root.children.is_empty());
    }

    #[test]
    fn removing_filter_preserves_sibling_subscription() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("sensors/temp").unwrap());
        index.insert(
            SessionId(2),
            TopicFilter::try_from("sensors/humidity").unwrap(),
        );
        index.remove(
            SessionId(1),
            &TopicFilter::try_from("sensors/temp").unwrap(),
        );
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/humidity").unwrap()),
            vec![SessionId(2)]
        )
    }

    #[test]
    fn removing_filter_preserves_hash_wildcard_subscription() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("sensors/temp").unwrap());
        index.insert(SessionId(2), TopicFilter::try_from("sensors/#").unwrap());
        index.remove(
            SessionId(1),
            &TopicFilter::try_from("sensors/temp").unwrap(),
        );

        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![SessionId(2)]
        )
    }

    #[test]
    fn top_level_wildcard_does_not_match_system_topic() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("#").unwrap());
        index.insert(SessionId(2), TopicFilter::try_from("$SYS/#").unwrap());
        assert_eq!(
            index.matching(&TopicName::try_from("$SYS/uptime").unwrap()),
            vec![SessionId(2)]
        )
    }

    #[test]
    fn top_level_plus_wildcard_does_not_match_system_topic() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("+/uptime").unwrap());
        assert_eq!(
            index.matching(&TopicName::try_from("$SYS/uptime").unwrap()),
            vec![]
        )
    }

    #[test]
    fn filter_matches_agrees_with_index_matching() {
        let filters = ["#", "+", "sensors/+", "sensors/#", "$SYS/#"];
        let topics = [
            "sensors",
            "sensors/temp",
            "sensors/",
            "$SYS/uptime",
            "sensors/temp/outside",
        ];

        for &filter_text in &filters {
            for &topic_text in &topics {
                let mut index = TopicIndex::new();
                let filter = TopicFilter::try_from(filter_text).unwrap();
                let topic = TopicName::try_from(topic_text).unwrap();
                let filter_matches = filter.matches(&topic);
                index.insert(SessionId(1), filter);
                assert_eq!(
                    index.matching(&topic).contains(&SessionId(1)),
                    filter_matches
                );
            }
        }
    }

    #[test]
    fn index_combines_matches_from_multiple_filters() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("sensors/+").unwrap());
        index.insert(SessionId(2), TopicFilter::try_from("sensors/#").unwrap());
        index.insert(SessionId(3), TopicFilter::try_from("sensors/temp").unwrap());

        let matches = index.matching(&TopicName::try_from("sensors/temp").unwrap());
        assert_eq!(matches.len(), 3);
        assert!(matches.contains(&SessionId(1)));
        assert!(matches.contains(&SessionId(2)));
        assert!(matches.contains(&SessionId(3)));
    }

    #[test]
    fn removing_nonexistent_subscriptions_preserves_existing_one() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("sensors/+").unwrap());
        index.remove(SessionId(2), &TopicFilter::try_from("sensors/+").unwrap());
        index.remove(
            SessionId(1),
            &TopicFilter::try_from("sensors/humidity").unwrap(),
        );
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![SessionId(1)]
        );
    }

    #[test]
    fn inserting_same_subscription_twice_returns_id_once() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("sensors/temp").unwrap());
        index.insert(SessionId(1), TopicFilter::try_from("sensors/temp").unwrap());
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![SessionId(1)]
        );
    }

    #[test]
    fn inserting_after_removal_returns_id() {
        let mut index = TopicIndex::new();
        index.insert(SessionId(1), TopicFilter::try_from("sensors/temp").unwrap());
        index.remove(
            SessionId(1),
            &TopicFilter::try_from("sensors/temp").unwrap(),
        );
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![]
        );
        index.insert(SessionId(1), TopicFilter::try_from("sensors/temp").unwrap());
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![SessionId(1)]
        );
    }

    #[test]
    fn clear_removes_all_subscriptions_for_a_session() {
        let session_1 = SessionId(1);
        let session_2 = SessionId(2);
        let mut index = TopicIndex::new();
        index.insert(session_1, TopicFilter::try_from("sensors/temp").unwrap());
        index.insert(
            session_1,
            TopicFilter::try_from("sensors/humidity").unwrap(),
        );
        index.insert(session_2, TopicFilter::try_from("sensors/temp").unwrap());
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![session_1, session_2]
        );
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/humidity").unwrap()),
            vec![session_1]
        );
        index.clear(session_1);
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![session_2]
        );
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/humidity").unwrap()),
            vec![]
        );
        index.clear(session_2);
        assert_eq!(index, TopicIndex::new());
    }

    #[test]
    fn clear_has_no_effect_for_non_existing_session() {
        let session_1 = SessionId(1);
        let mut index = TopicIndex::new();
        index.insert(session_1, TopicFilter::try_from("sensors/+").unwrap());
        index.clear(SessionId(2));
        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![session_1]
        );
        index.clear(session_1);
        index.clear(session_1);
        assert_eq!(index, TopicIndex::new());
    }

    #[test]
    fn overlapping_filter_does_not_return_multiple_subscriptions() {
        let session_1 = SessionId(1);
        let session_2 = SessionId(2);
        let mut index = TopicIndex::new();
        index.insert(session_1, TopicFilter::try_from("sensors/+").unwrap());
        index.insert(session_1, TopicFilter::try_from("sensors/#").unwrap());
        index.insert(session_2, TopicFilter::try_from("sensors/#").unwrap());

        assert_eq!(
            index.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![session_1, session_2]
        );
    }

    #[test]
    fn opening_sessions_registers_distinct_ids() {
        let mut shard = RoutingShard::new();
        let session_1 = shard.open_session();
        let session_2 = shard.open_session();
        assert_ne!(session_1, session_2);
        assert!(shard.has_session(session_1));
        assert!(shard.has_session(session_2));
    }

    #[test]
    fn new_shard_has_no_registered_sessions() {
        let shard = RoutingShard::new();
        assert!(!shard.has_session(SessionId(1)));
    }

    #[test]
    fn closing_session_preserves_other_sessions() {
        let mut shard = RoutingShard::new();
        let session_1 = shard.open_session();
        let session_2 = shard.open_session();
        shard.close_session(session_1);
        assert!(shard.has_session(session_2));
        assert!(!shard.has_session(session_1));
    }

    #[test]
    fn closing_session_twice_preserves_other_sessions() {
        let mut shard = RoutingShard::new();
        let session_1 = shard.open_session();
        let session_2 = shard.open_session();
        shard.close_session(session_1);
        shard.close_session(session_1);
        assert!(shard.has_session(session_2));
        assert!(!shard.has_session(session_1));
    }

    #[test]
    fn session_ids_are_not_reused_after_close() {
        let mut shard = RoutingShard::new();
        let session_1 = shard.open_session();
        shard.close_session(session_1);
        let session_2 = shard.open_session();
        assert_ne!(session_1, session_2);
        assert!(shard.has_session(session_2));
        assert!(!shard.has_session(session_1));
    }

    #[test]
    fn registered_sessions_can_subscribe() {
        let mut shard = RoutingShard::new();
        let session_1 = shard.open_session();
        let filter_1 = TopicFilter::try_from("sensors/+").unwrap();
        let topic_1 = TopicName::try_from("sensors/temp").unwrap();
        assert_eq!(shard.subscribe(session_1, filter_1), Ok(()));
        assert_eq!(shard.matching(&topic_1), vec![session_1]);
    }

    #[test]
    fn closing_session_removes_all_its_subscriptions() {
        let mut shard = RoutingShard::new();
        let session_a = shard.open_session();
        let session_b = shard.open_session();
        let temp_filter_a = TopicFilter::try_from("sensors/temp").unwrap();
        let hum_filter = TopicFilter::try_from("sensors/humidity").unwrap();
        let temp_filter_b = TopicFilter::try_from("sensors/temp").unwrap();
        let temp_topic = TopicName::try_from("sensors/temp").unwrap();
        let hum_topic = TopicName::try_from("sensors/humidity").unwrap();

        shard.subscribe(session_a, temp_filter_a).unwrap();
        shard.subscribe(session_a, hum_filter).unwrap();
        shard.subscribe(session_b, temp_filter_b).unwrap();

        assert_eq!(shard.matching(&temp_topic), vec![session_a, session_b]);
        assert_eq!(shard.matching(&hum_topic), vec![session_a]);

        shard.close_session(session_a);

        assert!(!shard.has_session(session_a));
        assert!(shard.has_session(session_b));
        assert_eq!(shard.matching(&temp_topic), vec![session_b]);
        assert_eq!(shard.matching(&hum_topic), vec![]);
    }

    #[test]
    fn unknown_session_cannot_subscribe() {
        let mut shard = RoutingShard::new();
        let result = shard.subscribe(SessionId(42), TopicFilter::try_from("sensors/+").unwrap());
        assert_eq!(result, Err(UnknownSession));
        assert_eq!(
            shard.matching(&TopicName::try_from("sensors/temp").unwrap()),
            vec![]
        );
    }

    #[test]
    fn unknown_session_cannot_publish() {
        let shard = RoutingShard::new();
        let publication = Publication {
            payload: b"21".to_vec(),
            topic: TopicName::try_from("sensors/temp").unwrap(),
        };
        let result = shard.publish(SessionId(42), publication);
        assert_eq!(result.unwrap_err(), UnknownSession);
    }

    #[test]
    fn publishing_shares_one_publication_between_recipients() {
        let mut shard = RoutingShard::new();
        let sub_1 = shard.open_session();
        let sub_2 = shard.open_session();
        let pub_1 = shard.open_session();
        let filter_1 = TopicFilter::try_from("sensors/temp").unwrap();
        let filter_2 = TopicFilter::try_from("sensors/+").unwrap();
        let topic_1 = TopicName::try_from("sensors/temp").unwrap();
        let payload_1 = b"21".to_vec();

        shard.subscribe(sub_1, filter_1).unwrap();
        shard
            .subscribe(sub_1, TopicFilter::try_from("sensors/#").unwrap())
            .unwrap();
        shard.subscribe(sub_2, filter_2).unwrap();
        let publication = Publication {
            topic: topic_1,
            payload: payload_1,
        };
        let deliveries = shard.publish(pub_1, publication).unwrap();

        assert_eq!(deliveries.len(), 2);
        assert!(
            deliveries
                .iter()
                .any(|delivery| delivery.recipient == sub_1)
        );
        assert!(
            deliveries
                .iter()
                .any(|delivery| delivery.recipient == sub_2)
        );
        assert!(Arc::ptr_eq(
            &deliveries[0].publication,
            &deliveries[1].publication
        ));

        let expected_topic = TopicName::try_from("sensors/temp").unwrap();

        for delivery in &deliveries {
            assert_eq!(delivery.publication.topic, expected_topic);
            assert_eq!(delivery.publication.payload.as_slice(), b"21");
        }
    }

    #[test]
    fn publishing_without_matches_returns_no_deliveries() {
        let mut shard = RoutingShard::new();
        let publisher = shard.open_session();
        let subscriber = shard.open_session();
        shard
            .subscribe(subscriber, TopicFilter::try_from("other/#").unwrap())
            .unwrap();
        let publication = Publication {
            topic: TopicName::try_from("sensors/temp").unwrap(),
            payload: b"21".to_vec(),
        };
        let deliveries = shard.publish(publisher, publication).unwrap();
        assert!(deliveries.is_empty());
    }

    proptest! {
        #[test]
        fn index_agrees_with_filter_for_generated_topics(
            prefix in prop::sample::select(vec!["sensors", "$SYS", "other"]),
            suffix in proptest::string::string_regex("[a-z]{0,5}(/[a-z]{0,5})?").unwrap(),
            filter_prop in prop::sample::select(vec!["sensors/+", "sensors/#", "+/+", "#", "$SYS/#"]),
        ) {
            let topic_text = format!("{prefix}/{suffix}");
            let topic = TopicName::try_from(topic_text.as_str()).unwrap();
            let mut index = TopicIndex::new();
            let filter = TopicFilter::try_from(filter_prop).unwrap();
            let filter_matches = filter.matches(&topic);
            index.insert(SessionId(1), filter);
            prop_assert_eq!(
                index.matching(&topic).contains(&SessionId(1)),
                filter_matches
            );
        }

    }
}
