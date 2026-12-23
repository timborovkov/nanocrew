use app::actions::nanos::open_conversation;
use app::actions::runs;
use app::models::{Color, Nano, Run, RunStatus, Trigger, User};
use app::services::runner::Runner;
use app::testing::{owner, space_of};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;

    open_conversation(&nano).await?;

    Ok((user, nano))
}

#[laravel::test]
async fn a_new_nano_gets_its_whole_profile(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/nanos")
        .acting_as(&user)
        .json(json!({ "space_id": space_of(&user), "name": "Pip", "role": "Note keeper", "job": "", "color": "teal", "glyph": 4 }))
        .await
        .assert_redirect();

    let nano = Nano::query().first_or_fail().await?;

    assert_eq!((nano.role.as_str(), nano.job.as_str()), ("Note keeper", ""));
    assert_eq!((nano.color, nano.glyph), (Color::Teal, 4));

    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("crew.0.role", "Note keeper")
        .equals("crew.0.color", "teal");

    Ok(())
}

#[laravel::test]
async fn saving_one_field_leaves_the_others_alone(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;

    app.patch(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .json(json!({ "role": "Editor", "seen": "" }))
        .await
        .assert_redirect();

    let saved = Nano::find_or_fail(nano.id).await?;

    assert_eq!(saved.role, "Editor");
    assert_eq!((saved.name, saved.job), (nano.name, nano.job));

    Ok(())
}

#[laravel::test]
async fn a_text_that_changed_meanwhile_is_not_overwritten(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;

    app.patch(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .json(json!({ "job": "Mine", "seen": "What it said before" }))
        .await
        .assert_invalid(&["job"]);

    assert_eq!(Nano::find_or_fail(nano.id).await?.job, nano.job);

    Ok(())
}

#[laravel::test]
async fn an_archived_nano_leaves_the_crew_and_comes_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let archive = format!("/nanos/{}/archive", nano.id);

    app.post(&archive).acting_as(&user).await.assert_redirect();
    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("crew", 0)
        .equals("archived.0.id", nano.id);

    app.delete(&archive).acting_as(&user).await.assert_redirect();
    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("archived", 0)
        .equals("crew.0.id", nano.id);

    Ok(())
}

#[laravel::test]
async fn an_archived_nano_takes_no_work(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;

    create!(Run {
        nano: &nano,
        user_id: nano.creator_id,
        trigger: Trigger::Message,
        status: RunStatus::Waiting,
        prompt: "Hi",
        prompt_saved: true,
        attempts: 1,
    })
    .await?;

    app.post(format!("/nanos/{}/archive", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "Hi" }))
        .await
        .assert_status(409);

    // The nano was loaded before it was archived, like in a request that raced with it...
    assert!(
        runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hi")
            .await
            .is_err()
    );

    let runs = Run::query().get().await?;

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Stopped);

    Ok(())
}

#[laravel::test]
async fn a_working_nano_is_not_archived(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let _held = laravel::resolve::<Runner>().await?.reserve(nano.id);

    app.post(format!("/nanos/{}/archive", nano.id))
        .acting_as(&user)
        .await
        .assert_status(409);

    assert!(Nano::find_or_fail(nano.id).await?.archived_at.is_none());

    Ok(())
}
