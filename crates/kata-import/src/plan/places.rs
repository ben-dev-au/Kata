// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where each of the file's decks goes. A deck told its collection goes
//! there: out of its parent, if its parent goes elsewhere. A deck told
//! nothing goes where its cards already here are, else where its parent
//! goes, else to the collection most of the file's cards are in, or none.
//! In none, it never joins a deck of its name holding only other cards.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kata_core::MAX_DECK_LEVELS;
use kata_core::ids::{CollectionId, DeckId};
use kata_core::store::{ImportCollection, SourceState, free_name};

use super::choices::Choices;

/// A deck here: its collection, if it's in one, and its path inside it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    collection: Option<CollectionId>,
    path: Arc<[String]>,
    /// The decks on that path: another may have the same names.
    decks: Arc<[DeckId]>,
}

/// Where the file's cards already here are.
#[derive(Default)]
pub(super) struct Here {
    /// By the file's deck: the decks its cards are in, with how many.
    decks: HashMap<Vec<String>, BTreeMap<Spot, u32>>,
    collections: BTreeMap<Option<CollectionId>, u32>,
}

impl Here {
    /// Notes where the card made from one in the file's deck `path` is.
    pub fn add(&mut self, path: &[String], state: &SourceState) {
        if state.deleted {
            return;
        }
        let collection = state.collection;
        *self.collections.entry(collection).or_insert(0) += 1;
        if !state.path.is_empty() {
            let (path_here, decks) = (Arc::clone(&state.path), Arc::clone(&state.decks));
            let spot = Spot { collection, path: path_here, decks };
            *self.decks.entry(path.to_vec()).or_default().entry(spot).or_insert(0) += 1;
        }
    }

    /// The deck here each of the file's decks is: the one most of its cards
    /// are in, or, for one with none of its own, the one holding the decks
    /// inside it under their own names.
    fn spots(&self) -> HashMap<Vec<String>, Spot> {
        let mut inside: HashMap<&[String], BTreeMap<Spot, u32>> = HashMap::new();
        for (path, spots) in &self.decks {
            for depth in 1..path.len() {
                let rest = &path[depth..];
                for (Spot { collection, path: here, decks }, n) in spots {
                    let Some(above) = here.strip_suffix(rest).filter(|above| !above.is_empty()) else {
                        continue;
                    };
                    let decks = Arc::from(&decks[..above.len()]);
                    let spot = Spot { collection: *collection, path: Arc::from(above), decks };
                    *inside.entry(&path[..depth]).or_default().entry(spot).or_insert(0) += n;
                }
            }
        }
        let mut found: HashMap<Vec<String>, Spot> =
            inside.iter().filter_map(|(path, spots)| Some((path.to_vec(), most(spots)?))).collect();
        found.extend(self.decks.iter().filter_map(|(path, spots)| Some((path.clone(), most(spots)?))));
        found
    }
}

/// The one counted most; of equals, the lowest.
fn most<K: Ord + Clone>(counts: &BTreeMap<K, u32>) -> Option<K> {
    counts.iter().max_by_key(|(k, n)| (**n, std::cmp::Reverse(*k))).map(|(k, _)| k.clone())
}

/// One of the file's decks with cards in a top deck here, or inside it: that
/// top deck, and how many.
type Origin<'h> = (&'h [String], DeckId, u32);

/// The top decks here that hold cards from the file, by collection and name.
struct Held<'h>(HashMap<(Option<CollectionId>, &'h str), Vec<Origin<'h>>>);

impl<'h> Held<'h> {
    fn new(here: &'h Here) -> Self {
        let mut held: HashMap<_, Vec<Origin>> = HashMap::new();
        for (path, spots) in &here.decks {
            for (spot, n) in spots {
                let of_name = held.entry((spot.collection, spot.path[0].as_str())).or_default();
                of_name.push((path, spot.decks[0], *n));
            }
        }
        Held(held)
    }

    fn at<'a>(&'a self, into: &ImportCollection, name: &'a str) -> Option<&'a Vec<Origin<'a>>> {
        match into {
            ImportCollection::Existing(id) => self.0.get(&(Some(*id), name)),
            ImportCollection::Nowhere => self.0.get(&(None, name)),
            ImportCollection::New(_) => None,
        }
    }

    fn has(&self, into: &ImportCollection, name: &str) -> bool {
        self.at(into, name).is_some()
    }

    /// The one of that name with most from the file's deck at `path` and those inside it.
    fn own(&self, into: &ImportCollection, name: &str, path: &[String]) -> Option<DeckId> {
        let mut counts: BTreeMap<DeckId, u32> = BTreeMap::new();
        for (_, deck, n) in self.at(into, name)?.iter().filter(|(from, ..)| from.starts_with(path)) {
            *counts.entry(*deck).or_insert(0) += n;
        }
        most(&counts)
    }
}

/// Where a deck goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Place {
    /// Its collection's place in `Places::collections`.
    pub into: usize,
    /// Its path inside that collection.
    pub path: Vec<String>,
    /// The first of the decks on it, as they are here, top first.
    pub here: Vec<DeckId>,
}

pub(super) struct Places {
    pub collections: Vec<ImportCollection>,
    pub decks: BTreeMap<Vec<String>, Place>,
}

impl Places {
    /// Places every deck in `paths`, and those above each.
    pub fn new<'p>(paths: impl IntoIterator<Item = &'p [String]>, choices: &Choices, here: &Here) -> Places {
        let mut all: BTreeSet<(usize, &[String])> = BTreeSet::new();
        for path in paths {
            for depth in (1..=path.len()).rev() {
                if !all.insert((depth, &path[..depth])) {
                    break;
                }
            }
        }
        let usual = ImportCollection::from(most(&here.collections).flatten());
        let spots = here.spots();
        let mut collections: Vec<ImportCollection> = Vec::new();
        let mut decks: BTreeMap<Vec<String>, Place> = BTreeMap::new();
        // Top decks taken by one of the file's, so another of the same name
        // coming out of its parent is told apart from it.
        let mut tops: HashSet<(usize, String)> = HashSet::new();
        // The top deck made for each of the file's whose decks went too deep.
        let mut apart: HashMap<(usize, &str), String> = HashMap::new();
        let held = Held::new(here);
        // Whether one of that name here holds other cards, and none from `path`.
        let is_others = |into: &ImportCollection, name: &str, path: &[String]| {
            if held.has(into, name) {
                held.own(into, name, path).is_none()
            } else {
                *into == ImportCollection::Nowhere && choices.taken.contains(name)
            }
        };
        // Shallowest first, so a deck's parent is always placed before it.
        for (depth, path) in all {
            let chosen = choices.collection(path);
            let known = spots
                .get(path)
                .filter(|spot| chosen.is_none_or(|c| *c == ImportCollection::from(spot.collection)));
            let place = if let Some(spot) = known {
                Place {
                    into: place_in(&mut collections, &ImportCollection::from(spot.collection)),
                    path: spot.path.to_vec(),
                    here: spot.decks.to_vec(),
                }
            } else {
                let above = decks.get(&path[..depth - 1]);
                let into = match (chosen, above) {
                    (Some(chosen), _) => place_in(&mut collections, chosen),
                    (None, Some(above)) => above.into,
                    (None, None) => place_in(&mut collections, &usual),
                };
                let wanted = &collections[into];
                let last = &path[depth - 1];
                match above.filter(|above| above.into == into) {
                    Some(above) if above.path.len() < MAX_DECK_LEVELS => {
                        let path = above.path.iter().chain([last]).cloned().collect();
                        Place { into, path, here: above.here.clone() }
                    }
                    // Too deep there: by the file's own path, from the top.
                    Some(_) => {
                        let top = match decks.get(&path[..1]) {
                            // Its own top deck, where that is still a top one there.
                            Some(Place { into: at, path, .. }) if *at == into && path.len() == 1 => {
                                path[0].clone()
                            }
                            _ => apart
                                .entry((into, path[0].as_str()))
                                .or_insert_with(|| {
                                    free_name(&path[0], |name| {
                                        tops.contains(&(into, name.to_string()))
                                            || is_others(wanted, name, &path[..1])
                                    })
                                })
                                .clone(),
                        };
                        tops.insert((into, top.clone()));
                        let here = held.own(wanted, &top, &path[..1]).into_iter().collect();
                        Place { into, path: [&[top], &path[1..]].concat(), here }
                    }
                    None => {
                        let top = free_name(last, |name| {
                            tops.contains(&(into, name.to_string())) || is_others(wanted, name, path)
                        });
                        let here = held.own(wanted, &top, path).into_iter().collect();
                        Place { into, path: vec![top], here }
                    }
                }
            };
            if let [top] = place.path.as_slice() {
                tops.insert((place.into, top.clone()));
            }
            decks.insert(path.to_vec(), place);
        }
        Places { collections, decks }
    }
}

/// The place of `wanted` in `collections`, joining them if it's new there.
pub(super) fn place_in(collections: &mut Vec<ImportCollection>, wanted: &ImportCollection) -> usize {
    collections.iter().position(|c| c == wanted).unwrap_or_else(|| {
        collections.push(wanted.clone());
        collections.len() - 1
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use kata_core::ids::CardId;
    use kata_core::model::CardKind;
    use kata_core::store::HeldAnswers;

    use super::*;
    use crate::plan::choices::RowChoice;

    fn path(p: &str) -> Vec<String> {
        p.split('/').filter(|s| !s.is_empty()).map(String::from).collect()
    }

    fn new(name: &str) -> ImportCollection {
        ImportCollection::New(name.into())
    }

    /// The decks on the way to `at`: the same each time for one collection and path.
    fn decks(collection: Option<CollectionId>, at: &str) -> Vec<DeckId> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let at = path(at);
        let id = |depth| {
            let mut hasher = DefaultHasher::new();
            (collection, &at[..depth]).hash(&mut hasher);
            let name = format!("00000000-0000-4000-8000-{:012x}", hasher.finish() >> 16);
            name.parse().unwrap()
        };
        (1..=at.len()).map(id).collect()
    }

    /// A card here, in the deck `at`.
    fn state(collection: Option<CollectionId>, at: &str) -> SourceState {
        SourceState {
            card: CardId::new(),
            kind: CardKind::Basic,
            collection,
            path: path(at).into(),
            decks: decks(collection, at).into(),
            version: 0,
            answers_to: 0,
            answered: None,
            shows: None,
            edited_since: false,
            deleted: false,
            tags: Vec::new(),
            asks: Vec::new(),
            held: HeldAnswers::default(),
            undone: HashSet::new(),
        }
    }

    fn here(cards: &[(&str, CollectionId, &str)]) -> Here {
        let mut here = Here::default();
        for (file, collection, at) in cards {
            here.add(&path(file), &state(Some(*collection), at));
        }
        here
    }

    /// Each deck as `collection: path`.
    fn placed(decks: &[&str], chosen: &[(&str, ImportCollection)], here: &Here) -> Vec<String> {
        let paths: Vec<Vec<String>> = decks.iter().map(|d| path(d)).collect();
        let mut choices = Choices::default();
        for (deck, collection) in chosen {
            let row = RowChoice { collection: Some(collection.clone()), ..RowChoice::default() };
            choices.decks.insert(path(deck), row);
        }
        let places = Places::new(paths.iter().map(Vec::as_slice), &choices, here);
        paths
            .iter()
            .map(|p| {
                let place = &places.decks[p];
                let into = match &places.collections[place.into] {
                    ImportCollection::New(name) => name.clone(),
                    ImportCollection::Existing(id) => id.to_string(),
                    ImportCollection::Nowhere => "nowhere".into(),
                };
                format!("{into}: {}", place.path.join("/"))
            })
            .collect()
    }

    #[test]
    fn a_new_file_goes_to_no_collection_with_its_levels() {
        let got = placed(&["A", "A/B/C"], &[], &Here::default());
        assert_eq!(got, ["nowhere: A", "nowhere: A/B/C"]);
    }

    #[test]
    fn a_top_deck_keeps_its_own_deck_in_its_own_collection() {
        let got = placed(&["A", "A/B", "D"], &[("A", new("A"))], &Here::default());
        assert_eq!(got, ["A: A", "A: A/B", "nowhere: D"]);
    }

    #[test]
    fn a_deck_with_another_collection_comes_out_of_its_parent() {
        let chosen = [("", new("All")), ("A/B", new("Bs")), ("A/B/C/D", new("All"))];
        let got = placed(&["A", "A/B", "A/B/C", "A/B/C/D", "A/E"], &chosen, &Here::default());
        assert_eq!(got, ["All: A", "Bs: B", "Bs: B/C", "All: D", "All: A/E"]);
    }

    #[test]
    fn a_deck_told_its_parents_collection_stays_inside() {
        let chosen = [("A", new("X")), ("A/B", new("X"))];
        assert_eq!(placed(&["A/B"], &chosen, &Here::default()), ["X: A/B"]);
    }

    #[test]
    fn decks_of_one_name_coming_out_together_stay_apart() {
        let chosen = [("A/Verbs", new("Grammar")), ("B/Verbs", new("Grammar"))];
        let got = placed(&["A/Verbs", "B/Verbs", "B/Verbs/Past"], &chosen, &Here::default());
        assert_eq!(got, ["Grammar: Verbs", "Grammar: Verbs 2", "Grammar: Verbs 2/Past"]);
    }

    #[test]
    fn a_deck_coming_out_stays_apart_from_one_that_came_out_before() {
        let one = CollectionId::new();
        let two = CollectionId::new();
        let here = here(&[("B/Verbs", one, "Verbs"), ("A", two, "A"), ("B", two, "B")]);
        let into = ImportCollection::Existing(one);
        let got = placed(&["A/Verbs", "B/Verbs"], &[("A/Verbs", into)], &here);
        assert_eq!(got, [format!("{one}: Verbs 2"), format!("{one}: Verbs")]);
    }

    #[test]
    fn a_deck_coming_out_stays_apart_however_the_other_was_changed_here() {
        let one = CollectionId::new();
        let out = [("B", new("Else")), ("B/Verbs", ImportCollection::Existing(one))];
        let of_b = |here: &Here, a: &str| placed(&[a, "B/Verbs"], &out, here).remove(1);
        // The deck inside it was renamed.
        let renamed = here(&[("A/Verbs/Past", one, "Verbs/Perfect")]);
        assert_eq!(of_b(&renamed, "A/Verbs/Past"), format!("{one}: Verbs 2"));
        // Most of its cards were moved out.
        let (easy, verbs) = (("A/Verbs", one, "Easy"), ("A/Verbs", one, "Verbs"));
        assert_eq!(of_b(&here(&[easy, easy, verbs]), "A/Verbs"), format!("{one}: Verbs 2"));
    }

    #[test]
    fn a_deck_goes_into_the_one_here_that_holds_only_its_own() {
        let one = CollectionId::new();
        let here = here(&[("Verbs/Irregular", one, "Verbs")]);
        assert_eq!(placed(&["Verbs"], &[], &here), [format!("{one}: Verbs")]);
    }

    #[test]
    fn new_cards_join_the_deck_their_neighbours_are_in() {
        let (one, two) = (CollectionId::new(), CollectionId::new());
        // Split by an earlier import, then renamed here.
        let here = here(&[("A/B", one, "A/B"), ("A/C", two, "Cs"), ("A/C", two, "Cs"), ("A/C", one, "Odd")]);
        let got = placed(&["A", "A/B", "A/C", "A/C/D", "New", "A/New"], &[], &here);
        let want = [
            format!("{one}: A"),
            format!("{one}: A/B"),
            format!("{two}: Cs"),
            format!("{two}: Cs/D"),
            // Nothing near: the collection most of the file is in.
            format!("{}: New", one.min(two)),
            format!("{one}: A/New"),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn a_choice_is_kept_over_where_the_neighbours_are() {
        let one = CollectionId::new();
        let here = here(&[("A", one, "Renamed")]);
        assert_eq!(placed(&["A/B"], &[("A", new("Else"))], &here), ["Else: A/B"]);
        // The same collection, chosen: still the deck its cards are in.
        let same = [("", ImportCollection::Existing(one))];
        assert_eq!(placed(&["A/B"], &same, &here), [format!("{one}: Renamed/B")]);
    }

    #[test]
    fn new_cards_join_decks_here_in_no_collection() {
        let one = CollectionId::new();
        let mut here = here(&[("A", one, "A")]);
        let mut moved = state(None, "Mine");
        for _ in 0..2 {
            here.add(&path("B"), &moved);
        }
        let got = placed(&["A", "B", "B/New", "Other"], &[], &here);
        assert_eq!(
            got,
            [
                format!("{one}: A"),
                "nowhere: Mine".into(),
                "nowhere: Mine/New".into(),
                "nowhere: Other".into()
            ]
        );
        // Told to go in none, it leaves the collection it is in.
        assert_eq!(placed(&["A"], &[("A", ImportCollection::Nowhere)], &here), ["nowhere: A"]);
        // One deleted here says nothing.
        moved.deleted = true;
        let mut gone = Here::default();
        gone.add(&path("B"), &moved);
        assert_eq!(placed(&["B"], &[], &gone), ["nowhere: B"]);
    }

    #[test]
    fn a_deck_in_no_collection_stays_apart_from_one_here_of_its_name() {
        let taken = Choices { taken: ["A".to_string()].into(), ..Choices::default() };
        let paths = [path("A"), path("A/B")];
        let at = |here: &Here| {
            let places = Places::new(paths.iter().map(Vec::as_slice), &taken, here);
            paths.each_ref().map(|p| places.decks[p].path.join("/"))
        };
        assert_eq!(at(&Here::default()), ["A 2", "A 2/B"]);
        let mut own = Here::default();
        own.add(&path("A"), &state(None, "A"));
        assert_eq!(at(&own), ["A", "A/B"], "the file's own cards are in it");
        // They are inside it, in a deck renamed here since.
        let mut renamed = Here::default();
        renamed.add(&path("A/C"), &state(None, "A/Renamed"));
        assert_eq!(at(&renamed), ["A", "A/B"]);
        // Each place says which deck here it is, as others may share its name.
        let places = Places::new(paths.iter().map(Vec::as_slice), &taken, &renamed);
        assert_eq!(paths.map(|p| places.decks[&p].here.clone()), [decks(None, "A"), decks(None, "A")]);
    }

    #[test]
    fn a_path_too_deep_once_joined_keeps_the_files_own() {
        let one = CollectionId::new();
        let deep = vec!["x"; MAX_DECK_LEVELS].join("/");
        let here = here(&[("A", one, &deep)]);
        assert_eq!(placed(&["A/B"], &[], &here), [format!("{one}: A/B")]);
        // In none, apart from one here of its name.
        let mut loose = Here::default();
        loose.add(&path("A"), &state(None, &deep));
        let taken = Choices { taken: ["A".to_string()].into(), ..Choices::default() };
        let places = Places::new([path("A/B"), path("A/C")].iter().map(Vec::as_slice), &taken, &loose);
        assert_eq!(["A/B", "A/C"].map(|p| places.decks[&path(p)].path.join("/")), ["A 2/B", "A 2/C"]);
    }

    #[test]
    fn a_path_too_deep_once_joined_keeps_clear_of_the_files_other_decks() {
        let deep = vec!["x"; MAX_DECK_LEVELS].join("/");
        let mut loose = Here::default();
        loose.add(&path("A"), &state(None, &deep));
        let taken = Choices { taken: ["A".to_string()].into(), ..Choices::default() };
        let paths = ["A/B", "A/C", "A 2", "A 2/D"].map(path);
        let places = Places::new(paths.iter().map(Vec::as_slice), &taken, &loose);
        assert_eq!(
            paths.each_ref().map(|p| places.decks[p].path.join("/")),
            ["A 3/B", "A 3/C", "A 2", "A 2/D"]
        );
        // One whose own top deck is still a top one goes in it.
        let mut moved = Here::default();
        moved.add(&path("A/B"), &state(None, &deep));
        let paths = ["A/B", "A/B/C"].map(path);
        let places = Places::new(paths.iter().map(Vec::as_slice), &Choices::default(), &moved);
        assert_eq!(places.decks[&paths[1]].path.join("/"), "A/B/C");
        assert_eq!(places.decks[&path("A")].path.join("/"), "A");
    }

    #[test]
    fn of_two_decks_here_of_one_name_the_file_s_is_the_one_with_most_of_its_cards() {
        let mut here = Here::default();
        let mut one = state(None, "A/B");
        here.add(&path("A/B"), &one);
        one.decks = [DeckId::new(), DeckId::new()].into();
        for _ in 0..2 {
            here.add(&path("A/C"), &SourceState { path: path("A/C").into(), ..one.clone() });
        }
        let new = [path("A/D")];
        let places = Places::new(new.iter().map(Vec::as_slice), &Choices::default(), &here);
        assert_eq!(places.decks[&new[0]].here, [one.decks[0]]);
    }
}
