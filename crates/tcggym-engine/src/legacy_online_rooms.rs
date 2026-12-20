// Published manifests predating online_rooms and life_tiebreaks, keyed by game, pack ID and rules release.
// Remove entries when these releases are retired. New releases must declare support.
pub(super) const RELEASES: &[(&str, &str, &str)] = &[
    ("onepiece", "onepiece-ruleset", "0.1.0"),
    ("onepiece", "onepiece-ruleset", "0.1.1"),
    ("onepiece", "onepiece-ruleset", "0.1.2-beta.1"),
];
