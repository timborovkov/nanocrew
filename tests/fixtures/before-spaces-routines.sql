-- What the later migrations of 2026_12_26 and those of 2026_12_27 make of `before-spaces-places.sql`,
-- with something from GitHub.
UPDATE "routines" SET "schedule" = '{"kind":"daily","time":"08:00:00"}', "next_run_at" = '2099-01-01 08:00:00' WHERE "id" = 1;
ALTER TABLE "computer_places" ADD COLUMN "setup" varchar;
ALTER TABLE "computer_places" ADD COLUMN "setup_problem" text;
ALTER TABLE "computer_places" ADD COLUMN "set_up_by" integer;
ALTER TABLE "computers" ADD COLUMN "may_have_left" tinyint(1) not null default '0';
ALTER TABLE "routines" ADD COLUMN "timers" text not null default '[]';
UPDATE "routines" SET "timers" = json_array(json_object('schedule', json("schedule"), 'next', strftime('%Y-%m-%dT%H:%M:%SZ', "next_run_at"))) WHERE json_extract("schedule", '$.kind') != 'manual';
ALTER TABLE "routines" DROP COLUMN "schedule";
ALTER TABLE "routines" ADD COLUMN "only_when" text not null default '[]';
ALTER TABLE "routines" ADD COLUMN "words_after_outside" tinyint(1) not null default '0';
CREATE TABLE "skipped_events" ("id" integer primary key autoincrement not null, "routine_id" integer not null, "reason" varchar not null, "created_at" datetime not null, "github_event" varchar, foreign key("routine_id") references "routines"("id") on delete cascade);
CREATE INDEX "skipped_events_routine_id_id_index" ON "skipped_events" ("routine_id", "id");
ALTER TABLE "routines" ADD COLUMN "github_id" varchar;
CREATE UNIQUE INDEX "routines_github_id_unique" ON "routines" ("github_id");
ALTER TABLE "routines" ADD COLUMN "encrypted_github_secret" text;
ALTER TABLE "routines" ADD COLUMN "github_version" integer not null default '0';
ALTER TABLE "routines" ADD COLUMN "github_events" text not null default '[]';
ALTER TABLE "routines" ADD COLUMN "events_after_outside" tinyint(1) not null default '0';
ALTER TABLE "runs" ADD COLUMN "github_event" varchar;
CREATE TABLE "github_deliveries" ("id" integer primary key autoincrement not null, "routine_id" integer not null, "event" varchar not null, "delivery_id" varchar not null, "signature" varchar not null, "body" text, "bytes" integer not null, "run_id" integer, "created_at" datetime not null, foreign key("routine_id") references "routines"("id") on delete cascade, foreign key("run_id") references "runs"("id") on delete set null);
CREATE UNIQUE INDEX "github_deliveries_routine_id_delivery_id_unique" ON "github_deliveries" ("routine_id", "delivery_id");
CREATE UNIQUE INDEX "github_deliveries_routine_id_signature_unique" ON "github_deliveries" ("routine_id", "signature");
UPDATE "routines" SET "github_id" = 'g' || "id", "encrypted_github_secret" = 'secret', "github_version" = 1, "github_events" = '["issues"]', "only_when" = '["urgent"]';
INSERT INTO "skipped_events" ("routine_id", "reason", "created_at", "github_event") SELECT "id", 'words', '2026-12-21 10:00:00', 'issues' FROM "routines";
INSERT INTO "github_deliveries" ("routine_id", "event", "delivery_id", "signature", "body", "bytes", "run_id", "created_at") SELECT "id", 'issues', '1', 'sha256=1', '{}', 2, (SELECT min("id") FROM "runs"), '2026-12-21 10:00:00' FROM "routines";
INSERT INTO "migrations" ("migration", "batch") VALUES ('2026_12_26_120000_add_setup_to_computer_places', 5), ('2026_12_26_130000_remember_what_copies_left', 5), ('2026_12_27_100000_let_routines_have_several_schedules', 6), ('2026_12_27_110000_let_routines_choose_by_words', 6), ('2026_12_27_120000_let_github_start_routines', 6);
