//! Things that wait in an order, each once.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

/// Things that wait, each once and with something said of it, in the order in which they are taken. To take one,
/// to put one down at either end or to strike one off costs next to nothing however many wait.
#[derive(Debug)]
pub(in crate::services::search) struct InOrder<K, V> {
    /// By its place, which is lower the sooner a thing is taken. Places go below zero, since a thing may be put
    /// before the first.
    by_place: BTreeMap<i64, (K, V)>,
    places: HashMap<K, i64>,
}

impl<K, V> Default for InOrder<K, V> {
    fn default() -> InOrder<K, V> {
        InOrder { by_place: BTreeMap::new(), places: HashMap::new() }
    }
}

impl<K: Copy + Eq + Hash, V> InOrder<K, V> {
    /// Puts `key` behind all others, from wherever it stood.
    pub(in crate::services::search) fn put_last(&mut self, key: K, value: V) {
        self.strike_off(&key);
        let place = self.by_place.last_key_value().map_or(0, |(last, _)| last + 1);
        self.put(place, key, value);
    }

    /// Puts `key` before all others, from wherever it stood.
    pub(in crate::services::search) fn put_first(&mut self, key: K, value: V) {
        self.strike_off(&key);
        let place = self.by_place.first_key_value().map_or(0, |(first, _)| first - 1);
        self.put(place, key, value);
    }

    fn put(&mut self, place: i64, key: K, value: V) {
        self.by_place.insert(place, (key, value));
        self.places.insert(key, place);
    }

    pub(in crate::services::search) fn take_first(&mut self) -> Option<(K, V)> {
        let (_, (key, value)) = self.by_place.pop_first()?;
        self.places.remove(&key);
        Some((key, value))
    }

    /// Takes `key` out, and gives what was said of it where it waited.
    pub(in crate::services::search) fn strike_off(&mut self, key: &K) -> Option<V> {
        let place = self.places.remove(key)?;
        self.by_place.remove(&place).map(|(_, value)| value)
    }

    pub(in crate::services::search) fn get(&self, key: &K) -> Option<&V> {
        self.by_place.get(self.places.get(key)?).map(|(_, value)| value)
    }

    /// Everything that waits, in its order.
    pub(in crate::services::search) fn keys(&self) -> impl Iterator<Item = K> + '_ {
        self.by_place.values().map(|(key, _)| *key)
    }

    pub(in crate::services::search) fn len(&self) -> usize {
        self.places.len()
    }

    pub(in crate::services::search) fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(order: &InOrder<char, u8>) -> String {
        assert_eq!(order.len(), order.keys().count());
        order.keys().collect()
    }

    #[test]
    fn each_waits_once_where_it_was_put_last_and_with_what_was_said_of_it_then() {
        let mut order = InOrder::default();
        for (key, said) in [('a', 1), ('b', 1), ('c', 1), ('a', 2)] {
            order.put_last(key, said);
        }
        assert_eq!((waiting(&order).as_str(), order.get(&'a')), ("bca", Some(&2)));
        for (key, said) in [('c', 3), ('d', 3)] {
            order.put_first(key, said);
        }
        assert_eq!((waiting(&order).as_str(), order.get(&'c')), ("dcba", Some(&3)));

        assert_eq!((order.strike_off(&'b'), order.strike_off(&'b')), (Some(1), None));
        assert_eq!(order.take_first(), Some(('d', 3)));
        assert_eq!((waiting(&order).as_str(), order.get(&'d')), ("ca", None));
        order.put_last('d', 4);
        assert_eq!(waiting(&order), "cad");
        assert_eq!([(); 4].map(|()| order.take_first().map(|(key, _)| key)), [Some('c'), Some('a'), Some('d'), None]);
        assert!(order.is_empty());
    }
}
