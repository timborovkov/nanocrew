/**
 * The apps whose logo is in `public/apps/`, by their ID in `src/services/apps.rs`. They come from Simple
 * Icons. An app without one there gets its first letter.
 */
const LOGOS = new Set([
    'google-calendar',
    'gmail',
    'cal-com',
    'calendly',
    'google-drive',
    'notion',
    'airtable',
    'miro',
    'linear',
    'atlassian',
    'asana',
    'clickup',
    'todoist',
    'hubspot',
    'intercom',
    'stripe',
    'square',
    'github',
    'gitlab',
    'sentry',
    'supabase',
    'neon',
    'cloudflare',
    'posthog',
    'railway',
    'render',
    'digitalocean',
    'netlify',
    'planetscale',
    'prisma',
    'grafana',
    'wix',
    'hugging-face',
]);

/** The address of an app's logo, if there is one. */
export function logoOf(app: string | null | undefined): string | undefined {
    return app && LOGOS.has(app) ? `/apps/${app}.svg` : undefined;
}
