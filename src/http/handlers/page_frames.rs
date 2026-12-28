use laravel::prelude::*;

use crate::actions::libraries;
use crate::actions::sources::{FONTS, SCRIPTS, STYLES};

/// Hands itself over to the HTML it gets from the page around it. There's nothing of any artifact in here,
/// so its address tells nobody anything.
const FRAME: &str = r#"<!doctype html>
<html lang="en">
    <head>
        <meta charset="utf-8" />
        <title>Artifact</title>
        <script>
            (() => {
                const app = window.parent;
                const isFromApp = (event) => app !== window && event.source === app;

                // Following a link in here is blocked, so the page around this one offers to open it...
                const follow = (event) => {
                    const link = event
                        .composedPath()
                        .find((part) => part.localName === 'a' && part.href);

                    if (!link || event.defaultPrevented) {
                        return;
                    }

                    // One that can't be read stays as it is, and the app ignores it...
                    const address = link.href.baseVal ?? link.href;
                    const href = URL.canParse(address, document.baseURI)
                        ? new URL(address, document.baseURI).href
                        : address;

                    // Browsers don't run these in a sandbox, though any other script in here may do the same...
                    if (href.startsWith('javascript:')) {
                        event.preventDefault();
                        (0, eval)(decodeURIComponent(href.slice('javascript:'.length)));
                    } else if (href.split('#')[0] !== location.href.split('#')[0]) {
                        event.preventDefault();
                        app.postMessage({ link: href }, '*');
                    }
                };

                // Only scripts handle a form. Sending it is blocked too, and would leave an empty page...
                const stay = (event) => {
                    const method =
                        event.submitter?.getAttribute('formmethod') ?? event.target.getAttribute('method');

                    // This kind only closes a dialog...
                    if (method?.toLowerCase() !== 'dialog') {
                        event.preventDefault();
                    }
                };

                const print = (event) => {
                    if (isFromApp(event) && event.data?.print) {
                        window.print();
                    }
                };

                // No policy covers a call to another browser, which can reach any server...
                delete window.RTCPeerConnection;
                delete window.webkitRTCPeerConnection;

                // What moves in here can take all the time there is to draw what someone types beside it. So
                // an animation that takes long leaves as much again free, unless they're busy in here, and
                // holds still while they type. Without that break, some browsers never get to telling it
                // that they do. It asks for its next frame as always, and only gets it later...
                const LONG = 25;
                const LONGEST_REST = 2000;
                const PAUSE = 400;
                const nextFrame = requestAnimationFrame.bind(window);
                const asked = new Map();
                let lastId = 0;
                let isComing = false;
                let isLong = false;
                let before = 0;
                let quietUntil = 0;

                const draw = (time) => {
                    let wait = 0;

                    if (before) {
                        const took = time - before;
                        isLong = took > LONG;
                        wait = isLong && !document.hasFocus() ? Math.min(took, LONGEST_REST) : 0;
                        before = 0;
                    }

                    if (isLong) {
                        wait = Math.max(wait, quietUntil - performance.now());
                    }

                    if (wait > 0) {
                        setTimeout(() => nextFrame(draw), wait);

                        return;
                    }

                    const callbacks = [...asked];
                    isComing = false;
                    callbacks.forEach(([id, callback]) => {
                        // One of them may have called off another...
                        if (asked.delete(id)) {
                            try {
                                callback(time);
                            } catch (error) {
                                reportError(error);
                            }
                        }
                    });
                    before = isComing ? time : 0;
                };

                // What CSS moves asks for no frames, so two of them tell whether drawing it takes long...
                let isHolding = false;
                const goOn = (held) => {
                    const wait = quietUntil - performance.now();

                    if (wait > 0) {
                        setTimeout(() => goOn(held), wait);

                        return;
                    }

                    isHolding = false;
                    held.filter(({ playState }) => playState === 'paused').forEach((one) => one.play());
                };
                const hold = (event) => {
                    if (!isFromApp(event) || !event.data?.typing) {
                        return;
                    }

                    quietUntil = performance.now() + PAUSE;

                    if (!isHolding) {
                        isHolding = true;
                        nextFrame((first) =>
                            nextFrame((second) => {
                                const held =
                                    second - first > LONG
                                        ? document
                                              .getAnimations()
                                              .filter(({ playState }) => playState === 'running')
                                        : [];

                                held.forEach((one) => one.pause());
                                goOn(held);
                            }),
                        );
                    }
                };

                window.requestAnimationFrame = (callback) => {
                    asked.set(++lastId, callback);

                    if (!isComing) {
                        isComing = true;
                        nextFrame(draw);
                    }

                    return lastId;
                };
                window.cancelAnimationFrame = (id) => void asked.delete(id);

                addEventListener('message', (event) => {
                    if (!isFromApp(event) || typeof event.data?.source !== 'string') {
                        return;
                    }

                    // This takes away every listener, so the ones that stay come after it...
                    document.open();
                    addEventListener('click', follow);
                    addEventListener('submit', stay);
                    addEventListener('message', print);
                    addEventListener('message', hold);
                    document.write(event.data.source);
                    document.close();
                });

                app.postMessage({ ready: true }, '*');
            })();
        </script>
    </head>
    <body></body>
</html>
"#;

/// What HTML that a nano made may do. `sandbox` without `allow-same-origin` gives it an origin of its own, so
/// it never gets to the app, its cookies or what it keeps. Libraries and fonts load from a few well-known
/// places, unless whoever runs the install turned that off, and nothing else does, and what gets out is in docs/architecture.md, under HTML.
/// Where it may go is up to the page around it (`frame-src` in `http::middleware`). `form-action` lets a
/// script handle a form that never gets sent.
fn policy(loads_libraries: bool) -> String {
    let from = |sites: &[&str]| {
        if loads_libraries {
            sites.join(" ")
        } else {
            String::new()
        }
    };

    format!(
        "sandbox allow-scripts allow-forms allow-modals; default-src 'none'; \
         script-src 'unsafe-inline' 'unsafe-eval' {}; style-src 'unsafe-inline' {}; font-src data: {}; \
         img-src data: blob:; media-src data: blob:; worker-src blob:; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'self'",
        from(SCRIPTS),
        from(STYLES),
        from(FONTS),
    )
}

/// The empty frame that shows HTML, in the app and on a shared page alike.
pub async fn show() -> laravel::Result<Response> {
    let policy = policy(libraries::may_load().await?);

    Ok(FRAME.with_headers([
        ("content-type", "text/html; charset=utf-8".to_owned()),
        ("content-security-policy", policy),
        // The places it loads from needn't know whose Nanocrew this is...
        ("referrer-policy", "no-referrer".to_owned()),
        ("x-dns-prefetch-control", "off".to_owned()),
    ]))
}
