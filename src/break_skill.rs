//! "Break this skill into pieces": what the AI does when it's asked in so
//! many words. So the steps are here, in every
//! assistant's rules: the skill's note gets a title, and each piece becomes
//! a short note under it, in learning order.
//!
//! The limits aren't here: locked and hands-off notes, asking first and
//! Undo are the tools' own (`mcp`, `ai_journal`), as for any other change.

/// A message that asks for it, for the tests.
#[cfg(test)]
pub const ASK: &str = "Break this skill into pieces";

/// The steps, for `compose_prompt` and `compose_ollama_prompt`.
pub const RULE: &str = "When the user asks to break a skill or a subject into pieces, the pieces become notes under the current note, not a list inside it:\n\
a. A skill or subject the user names in the message comes first. If the message names none, the skill is what the current note's title says or, when it has no title or is \"Untitled\", what its text says. If none of them says, ask which skill and change nothing.\n\
b. Call `list_notes` with the current note as `parent`. If there are notes under it already, change nothing: say what's there, and ask whether to add what's missing. Never make a piece that's there again.\n\
c. If the note has no title or is \"Untitled\", name it after the skill, in a few words: `run_command` with id `note.rename` and args `note` and `title`. A title the user gave stays, also when the message names another skill, and so does the note's text.\n\
d. Call `create_note` once for each piece, with the current note as `parent`: about six for a normal skill, fewer for a small one. Make them one at a time, in the order to learn them, each after the one before is made. The title is two to four words, without a number. The text is short: one or two sentences on what the piece is, then one thing to practise.\n\
e. Then say in one or two sentences how many there are and which to start with. Don't list them again.\n\
If a step is refused, stop there and say why.\n\n";

#[cfg(test)]
#[path = "break_skill_tests.rs"]
mod tests;
