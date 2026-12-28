//! Which of fwd's own properties are the Commons' now, and which components a record is in for it.

use std::collections::HashMap;

use ankurah::Value as New;
use ankurah_commons::messaging;
use ankurah_commons::records::{
    AcceptanceCriteria, Closed, Created, Description, Edited, Labels, Priority, Reason, Title,
};

use crate::carry::c8df01cc::shapes::{Id32, Value as Old};
use crate::carry::c8df01cc::survey::Declaration;
use crate::carry::translation::plan::{ComesWith, Constant, Moved, NewDefinition};
use crate::fwd::commons::{component, property, Minted};
use crate::fwd::former::kinds::{Kind, PLACEMENT, PROJECT_OF};
use crate::fwd::former::own::Own;
use crate::fwd::refusal::Refusal;

/// A property of fwd's own whose every value goes elsewhere. The rest of a component stays where it is.
struct Move {
    of: Kind,
    property: &'static str,
    to: To,
}

enum To {
    /// To this property of the Commons.
    Commons(ankurah::EntityId),
    /// To the project of fwd's own [`PLACEMENT`].
    Placement,
}

fn moves() -> [Move; 18] {
    use Kind::*;
    let commons = |of, property, to| Move { of, property, to: To::Commons(to) };
    [
        commons(Task, "title", property::<Title>("title")),
        commons(Task, "what", property::<Description>("description")),
        commons(Task, "why", property::<Reason>("reason")),
        commons(Task, "done_when", property::<AcceptanceCriteria>("criteria")),
        commons(Task, "priority", property::<Priority>("priority")),
        commons(Task, "labels", property::<Labels>("labels")),
        commons(Scope, "title", property::<Title>("title")),
        commons(Decision, "title", property::<Title>("title")),
        Move { of: Message, property: PROJECT_OF, to: To::Placement },
        commons(Message, "author", property::<Created>("by")),
        commons(Message, "created", property::<Created>("created")),
        commons(Message, "content", property::<messaging::Message>("content")),
        commons(Message, "reply_to", property::<messaging::Message>("reply_to")),
        commons(Message, "thread", property::<messaging::Message>("thread")),
        commons(Message, "edited", property::<Edited>("edited")),
        commons(Message, "edited_by", property::<Edited>("by")),
        commons(Message, "resolved", property::<Closed>("closed")),
        commons(Message, "resolved_by", property::<Closed>("by")),
    ]
}

/// The declarations of the properties that move, as far as the store has them. Neither they nor the
/// definitions of the properties are carried: a catalog that has a task declare a title answers a selection
/// by it with nothing, and one that has two components of a read declare one name refuses the read.
pub fn moved_declarations<'a>(own: &Own<'a>) -> Vec<&'a Declaration> {
    moves().iter().filter_map(|moved| own.declaration(moved.of.component(), moved.property)).collect()
}

/// The properties that move and that a component of fwd's does not have, though the store has the component.
/// Every build that wrote such a store defined them all together, so one that is not there has another name,
/// and what is under it would stay where no build of fwd looks for it.
pub fn moved_and_not_defined(own: &Own) -> Vec<Refusal> {
    let moves = moves();
    let there = moves.iter().filter(|moved| own.component(moved.of.component()).is_some());
    let not_defined = there.filter(|moved| own.declaration(moved.of.component(), moved.property).is_none());
    not_defined.map(|moved| Refusal::NotDefined { component: moved.of.component(), property: moved.property }).collect()
}

pub(super) fn moved(own: &Own, minted: &Minted) -> HashMap<Id32, Moved> {
    let of_fwds_own = moves().into_iter().filter_map(|moved| {
        let from = own.property(moved.of.component(), moved.property)?;
        let to = match moved.to {
            To::Commons(to) => NewDefinition::Of(to),
            To::Placement => NewDefinition::InPlaceOf(own.property(PLACEMENT, PROJECT_OF)?),
        };
        Some((from, Moved::To(to)))
    });
    let intention = |name| minted.property(Kind::Intention.component(), name).old;
    let of_an_intention = [
        (intention("title"), Moved::To(NewDefinition::Of(property::<Title>("title")))),
        // A string there, and a text that several can write at a time here.
        (intention("description"), Moved::ToText(NewDefinition::Of(property::<Description>("description")))),
    ];
    of_fwds_own.chain(of_an_intention).collect()
}

/// A read of several components finds the records that are in every one of them, and says nothing of the
/// others. So a record is in each from the start, whatever it has to say there.
pub(super) fn brings(own: &Own, minted: &Minted) -> HashMap<Id32, Vec<NewDefinition>> {
    let title = || NewDefinition::Of(component::<Title>());
    let description = || NewDefinition::Of(component::<Description>());
    let of_a_task = vec![
        title(),
        description(),
        NewDefinition::Of(component::<Reason>()),
        NewDefinition::Of(component::<AcceptanceCriteria>()),
        NewDefinition::Of(component::<Priority>()),
        NewDefinition::Of(component::<Labels>()),
    ];
    let mut brings = HashMap::from([(minted.component(Kind::Intention.component()).old, vec![title(), description()])]);
    let mut of_fwds_own = |kind: Kind, brought| {
        if let Some(component) = own.component(kind.component()) {
            brings.insert(component, brought);
        }
    };
    of_fwds_own(Kind::Task, of_a_task);
    of_fwds_own(Kind::Scope, vec![title()]);
    of_fwds_own(Kind::Decision, vec![title()]);
    // Without a placement in the store there is no message in it either, or it is refused.
    if let Some(placement) = own.component(PLACEMENT) {
        let commons = [component::<messaging::Message>(), component::<Created>()].map(NewDefinition::Of);
        of_fwds_own(Kind::Message, [NewDefinition::InPlaceOf(placement)].into_iter().chain(commons).collect());
    }
    brings
}

/// A message is edited, or resolved, where it is in the component that says so.
pub(super) fn comes_with(own: &Own) -> Vec<ComesWith> {
    let of_a_message = |name| own.property(Kind::Message.component(), name);
    let edited = of_a_message("edited").map(|edited| ComesWith {
        component: NewDefinition::Of(component::<Edited>()),
        value: edited,
        beside: of_a_message("edited_by").into_iter().collect(),
        constant: None,
        can_be_cleared: false,
        only_where: None,
    });
    let resolved = of_a_message("resolved").map(|resolved| ComesWith {
        component: NewDefinition::Of(component::<Closed>()),
        value: resolved,
        beside: of_a_message("resolved_by").into_iter().collect(),
        constant: Some(Constant {
            property: NewDefinition::Of(property::<Closed>("outcome")),
            value: New::String("resolved".to_owned()),
        }),
        can_be_cleared: true,
        only_where: of_a_message("status").map(|status| (status, Old::String("resolved".to_owned()))),
    });
    edited.into_iter().chain(resolved).collect()
}
