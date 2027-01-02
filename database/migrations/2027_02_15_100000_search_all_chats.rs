use laravel::db::Transaction;

/// An index over what was said, for `actions::search`. It only has the parts of three characters that each message
/// has, and none of its text. So it finds words in any language and in the middle of others, and whoever asks has to
/// look at the message itself. Triggers keep it right, whatever writes to those tables.
///
/// The views say what's in it. Instructions for routines, notes that Nanocrew writes by itself, quiet runs and what
/// guests wrote aren't. In Russian, people often write е for ё.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "CREATE VIEW chat_texts AS
        SELECT id, conversation_id,
            REPLACE(REPLACE(COALESCE(json_extract(meta, '$.picked'), content), 'ё', 'е'), 'Ё', 'Е') AS words
        FROM agent_conversation_messages
        WHERE conversation_id NOT LIKE 'guest-%' AND json_extract(meta, '$.quiet') IS NULL
            AND COALESCE(json_extract(meta, '$.picked'), content) <> ''
            AND (role = 'assistant' OR role = 'user' AND COALESCE(json_extract(meta, '$.trigger'), 'message')
                IN ('message', 'mail', 'sms', 'artifact', 'inbox', 'request', 'answer'))",
        "CREATE VIEW group_texts AS
        SELECT id, group_id, REPLACE(REPLACE(COALESCE(picked, text), 'ё', 'е'), 'Ё', 'Е') AS words
        FROM group_messages WHERE COALESCE(picked, text) <> ''",
        "CREATE VIRTUAL TABLE chat_words USING fts5(
            words, content = '', contentless_delete = 1, detail = none, tokenize = 'trigram remove_diacritics 1'
        )",
        "CREATE VIRTUAL TABLE group_words USING fts5(
            words, content = '', contentless_delete = 1, detail = none, tokenize = 'trigram remove_diacritics 1'
        )",
        "INSERT INTO chat_words (rowid, words) SELECT id, words FROM chat_texts",
        "INSERT INTO group_words (rowid, words) SELECT id, words FROM group_texts",
        // `finish_begun_step` may have moved it into an earlier row by now, so it looks whether it's still there...
        "CREATE TRIGGER add_chat_words AFTER INSERT ON agent_conversation_messages
        BEGIN
            INSERT INTO chat_words (rowid, words) SELECT id, words FROM chat_texts WHERE id = NEW.id;
        END",
        // Most changes are to a call that began, which are many, and leave the words alone...
        "CREATE TRIGGER change_chat_words AFTER UPDATE ON agent_conversation_messages
        WHEN OLD.content IS NOT NEW.content
            OR json_extract(OLD.meta, '$.quiet') IS NOT json_extract(NEW.meta, '$.quiet')
            OR json_extract(OLD.meta, '$.picked') IS NOT json_extract(NEW.meta, '$.picked')
            OR json_extract(OLD.meta, '$.trigger') IS NOT json_extract(NEW.meta, '$.trigger')
        BEGIN
            DELETE FROM chat_words WHERE rowid = OLD.id;
            INSERT INTO chat_words (rowid, words) SELECT id, words FROM chat_texts WHERE id = NEW.id;
        END",
        "CREATE TRIGGER remove_chat_words AFTER DELETE ON agent_conversation_messages
        BEGIN
            DELETE FROM chat_words WHERE rowid = OLD.id;
        END",
        "CREATE TRIGGER add_group_words AFTER INSERT ON group_messages
        BEGIN
            INSERT INTO group_words (rowid, words) SELECT id, words FROM group_texts WHERE id = NEW.id;
        END",
        "CREATE TRIGGER change_group_words AFTER UPDATE OF text, picked ON group_messages
        BEGIN
            DELETE FROM group_words WHERE rowid = OLD.id;
            INSERT INTO group_words (rowid, words) SELECT id, words FROM group_texts WHERE id = NEW.id;
        END",
        "CREATE TRIGGER remove_group_words AFTER DELETE ON group_messages
        BEGIN
            DELETE FROM group_words WHERE rowid = OLD.id;
        END",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
