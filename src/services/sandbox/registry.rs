//! Asks a registry which version of an image it has now, without downloading it.

use std::time::Duration;

use laravel::http::client::{Client, Response};
use serde_json::Value;

use super::docker::unavailable;

const TIMEOUT: Duration = Duration::from_secs(20);
/// One for several architectures comes first, because that's the one whose digest `docker pull` keeps.
const MANIFESTS: &str = "application/vnd.oci.image.index.v1+json, \
    application/vnd.docker.distribution.manifest.list.v2+json, \
    application/vnd.oci.image.manifest.v1+json, \
    application/vnd.docker.distribution.manifest.v2+json";

/// The digest an image has now, like `sha256:…`. Only works for a public image, as downloading does.
pub async fn digest(image: &str, client: &Client) -> laravel::Result<String> {
    if let Some((_, digest)) = image.split_once('@') {
        return checked(digest);
    }

    let address = address(image);
    let ask = async |token: Option<&str>| {
        let request = client.head(&address).accept(MANIFESTS).timeout(TIMEOUT);
        let request = match token {
            Some(token) => request.token(token),
            None => request,
        };

        request.await.map_err(unavailable)
    };
    let mut answer = ask(None).await?;

    if answer.status() == 401 {
        let token = token(&answer, client).await?;
        answer = ask(Some(&token)).await?;
    }

    if answer.failed() {
        return Err(unavailable(format!(
            "the image's registry answered {}",
            answer.status()
        )));
    }

    checked(answer.header("Docker-Content-Digest").unwrap_or_default())
}

/// Registries want a token also for what everyone may read, and say where anyone gets one.
async fn token(refusal: &Response, client: &Client) -> laravel::Result<String> {
    let asks = refusal.header("WWW-Authenticate").unwrap_or_default();
    // Like `Bearer realm="…",service="…",scope="…"`...
    let part = |name: &str| {
        let (_, rest) = asks.split_once(&format!("{name}=\""))?;

        rest.split_once('"').map(|(value, _)| value)
    };
    let realm = part("realm").filter(|realm| realm.starts_with("https://"));
    let realm = realm.ok_or_else(|| unavailable("the image's registry wants a sign-in"))?;
    let query: Vec<_> = ["service", "scope"]
        .into_iter()
        .filter_map(|name| Some((name, part(name)?)))
        .collect();
    let answer = client
        .get(realm)
        .query(query)
        .timeout(TIMEOUT)
        .await
        .map_err(unavailable)?;
    let answer: Value = answer.json().unwrap_or_default();

    answer["token"]
        .as_str()
        .or_else(|| answer["access_token"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| unavailable("the image's registry gives no one a token"))
}

/// Whether an image's name says which registry it's from, and leaves open which version. One without a registry
/// may only be on this machine.
pub fn can_have_newer(image: &str) -> bool {
    !image.contains('@') && split_registry(image).is_some()
}

fn split_registry(name: &str) -> Option<(&str, &str)> {
    name.split_once('/')
        .filter(|(registry, _)| registry.contains(['.', ':']) || *registry == "localhost")
}

/// Where a registry has an image. As for Docker, a name without a registry is one on Docker Hub.
fn address(image: &str) -> String {
    let (name, tag) = match image.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => (name, tag),
        _ => (image, "latest"),
    };
    let (registry, name) = split_registry(name).unwrap_or(("docker.io", name));

    match (registry, name.contains('/')) {
        ("docker.io", false) => format!("https://registry-1.docker.io/v2/library/{name}/manifests/{tag}"),
        ("docker.io", true) => format!("https://registry-1.docker.io/v2/{name}/manifests/{tag}"),
        _ => format!("https://{registry}/v2/{name}/manifests/{tag}"),
    }
}

fn checked(digest: &str) -> laravel::Result<String> {
    let is_digest = digest
        .strip_prefix("sha256:")
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));

    if is_digest {
        Ok(digest.to_owned())
    } else {
        Err(unavailable("the image's registry didn't say which version it has"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_name_with_a_registry_and_no_exact_version_can_have_a_newer_one() {
        for (image, can) in [
            ("ghcr.io/someone/computer", true),
            ("ghcr.io/someone/computer:latest", true),
            ("localhost:5000/computer", true),
            ("ghcr.io/someone/computer@sha256:12", false),
            // Built on this machine, or as good as...
            ("nanocrew-computer", false),
            ("someone/computer:2", false),
        ] {
            assert_eq!(can_have_newer(image), can, "{image}");
        }
    }

    #[test]
    fn an_image_is_looked_for_where_docker_would() {
        for (image, expected) in [
            ("debian", "registry-1.docker.io/v2/library/debian/manifests/latest"),
            (
                "debian:trixie-slim",
                "registry-1.docker.io/v2/library/debian/manifests/trixie-slim",
            ),
            (
                "someone/tools",
                "registry-1.docker.io/v2/someone/tools/manifests/latest",
            ),
            (
                "docker.io/someone/tools",
                "registry-1.docker.io/v2/someone/tools/manifests/latest",
            ),
            ("ghcr.io/someone/tools:2", "ghcr.io/v2/someone/tools/manifests/2"),
            ("example.com:5000/tools", "example.com:5000/v2/tools/manifests/latest"),
        ] {
            assert_eq!(address(image), format!("https://{expected}"), "{image}");
        }
    }
}
