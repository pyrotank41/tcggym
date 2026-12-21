//! Short action cues for the current One Piece effect. Only compiled, public
//! card definitions are used. Never predict a target or a resolved result.
use tcggym_engine::catalog::{Block, Ruleset, Who};

pub(super) fn steps(rs: &Ruleset, actions: &[Block]) -> Vec<String> {
    actions.iter().map(|a| cue(rs, a)).collect()
}

fn count(n: u32, up_to: bool) -> String {
    format!(
        "{}{n} card{}",
        if up_to { "up to " } else { "" },
        if n == 1 { "" } else { "s" }
    )
}

fn cue(rs: &Ruleset, action: &Block) -> String {
    use Block::*;
    match action {
        Draw {
            count: n,
            amount: None,
            up_to,
            who: Who::SelfPlayer,
        } => format!("Draw {}", count(*n, *up_to)),
        Mill {
            count: n,
            amount: None,
            up_to,
            who: Who::SelfPlayer,
            ..
        } => format!("Trash {} from the top of your deck", count(*n, *up_to)),
        Discard {
            count: n,
            amount: None,
            who: Who::SelfPlayer,
            random: false,
        } => format!("Trash {} from your hand", count(*n, false)),
        Draw { .. } | DrawTo { .. } => "Card draw".into(),
        Mill { .. } => "Trash from the top of the deck".into(),
        Discard { .. } | DiscardTo { .. } => "Discard from hand".into(),
        TakeBuffer { to, .. } => format!("Move Life cards to {}", rs.zones[*to].name),
        AddToDamage { .. } => "Add to Life".into(),
        AddResources { rested, .. } => {
            format!("Add {} DON!!", if *rested { "rested" } else { "active" })
        }
        Give { .. } | MoveGiven { .. } => "Attach DON!!".into(),
        ReturnResources { .. } | ReturnChosen { .. } => "Return DON!! to the DON!! deck".into(),
        SetRest { rested, .. } | SetRestSelf { rested } | SetResources { rested, .. } => if *rested
        {
            "Rest a card"
        } else {
            "Set a card active"
        }
        .into(),
        Grant { flag, .. } => format!("Grant {}", rs.flags[*flag].name),
        Bonus {
            stat,
            amount,
            scale: None,
            to_zero: false,
            ..
        } => format!("Change {} by {amount:+}", rs.stats[*stat]),
        Bonus { stat, .. } | SetBase { stat, .. } => format!("Change {}", rs.stats[*stat]),
        Play { .. } => "Play a card".into(),
        Remove { .. } | RemoveThat { .. } => "K.O. effect".into(),
        Move { to, .. } | MoveSelf { to, .. } | MoveThat { to, .. } => {
            format!("Move to {}", rs.zones[*to].name)
        }
        LookTop { play: true, .. } => "Play a card from the cards you look at".into(),
        LookTop { to, .. } | Search { to, .. } if *to != rs.roles.hand => {
            format!("Move to {}", rs.zones[*to].name)
        }
        LookTop {
            count: n,
            count_up_to,
            ..
        } => format!(
            "Look at {} from the top of the deck",
            count(*n, *count_up_to)
        ),
        Reveal { .. } | RevealTop { .. } => "Reveal cards".into(),
        Choose { .. } => "Choose an effect".into(),
        Select { .. } => "Select a card".into(),
        Damage { .. } => "Deal damage".into(),
        CancelAction => "Cancel the attack".into(),
        ExtraTurn => "Take an extra turn".into(),
        // Never scan past branches into another outcome.
        Check { .. } | SetNumber { .. } => String::new(),
        _ => "Check the card for the full effect".into(),
    }
}
