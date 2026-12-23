-- What the migrations of 2026_12_26 make of `before-spaces-groups.sql`.
CREATE TABLE "computers" ("id" integer primary key autoincrement not null, "sandbox" varchar not null, "place" varchar not null, "created_at" datetime, "updated_at" datetime, "brought" varchar, "brought_to" varchar, "bring_problem" text);
CREATE UNIQUE INDEX "computers_sandbox_place_unique" ON "computers" ("sandbox", "place");
CREATE TABLE "computer_places" ("id" integer primary key autoincrement not null, "place" varchar not null, "chosen" tinyint(1) not null default '0', "encrypted_key" text, "key_hint" varchar, "account" varchar, "created_at" datetime, "updated_at" datetime);
INSERT INTO "computers" ("sandbox", "place") SELECT "sandbox", 'local' FROM "nanos" UNION SELECT "sandbox", 'local' FROM "leftover_computers";
DROP TABLE "leftover_computers";
INSERT INTO "migrations" ("migration", "batch") VALUES ('2026_12_26_100000_create_computers_tables', 4), ('2026_12_26_110000_add_brought_over_to_computers', 4);
