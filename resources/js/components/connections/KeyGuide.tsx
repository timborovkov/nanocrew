import GitHubPermissions from '@/components/connections/GitHubPermissions';
import { Fact, Page, Steps } from '@/components/connections/GuideParts';
import type { App } from '@/lib/connections';
import { slackAppPage } from '@/lib/registrars';
import type { Registrar } from '@/lib/registrars';

/** What a key for HubSpot has to allow, for the tools in `services/api/own/hubspot.yaml`. */
const HUBSPOT_SCOPES = ['contacts', 'companies', 'deals', 'tickets'];

interface Props {
    app: App;
    /** The company it's from, if that only lets in registered apps. */
    registrar?: Registrar;
}

/** Says where to get a key for an app, and what to allow it. */
export default function KeyGuide({ app, registrar }: Props) {
    switch (app.id) {
        case 'github':
            return <GitHubPermissions />;
        case 'hubspot':
            return <HubSpot />;
        case 'asana':
            return <Asana />;
        case 'slack':
            return registrar && <Slack page={slackAppPage(registrar)} />;
        case 'google-maps':
            return <GoogleMaps page={app.token_page ?? ''} />;
        default:
            return <KeyPage app={app} />;
    }
}

function HubSpot() {
    return (
        <>
            <Steps>
                <li>
                    Open <Page href="https://app.hubspot.com">HubSpot</Page>, go to Development,
                    Keys, Service keys, and choose “Create service key”.
                </li>
                <li>
                    Give it a name, choose “Add new scope” and pick these:
                    <ul className="mt-2 list-disc space-y-1 pl-5 text-body-sm">
                        {HUBSPOT_SCOPES.map((name) => (
                            <li key={name}>
                                <code>crm.objects.{name}.read</code>, and <code>.write</code> to let
                                nanos change them
                            </li>
                        ))}
                        <li>
                            <code>crm.objects.owners.read</code>
                        </li>
                    </ul>
                </li>
                <li>Create it, open it, choose “Show” and copy it below.</li>
            </Steps>
            <Fact>
                You need to be a super admin at HubSpot, or have access to its developer tools. The
                key works for the whole account, not only for what you see yourself.
            </Fact>
        </>
    );
}

function Asana() {
    return (
        <>
            <Steps>
                <li>
                    Open <Page href="https://app.asana.com/0/my-apps">your apps at Asana</Page> and
                    choose “Create new token”.
                </li>
                <li>Give it a name and create it.</li>
                <li>Copy it below. Asana shows it only once.</li>
            </Steps>
            <Fact>It can do everything you can do at Asana, and doesn’t expire.</Fact>
        </>
    );
}

function Slack({ page }: { page: string }) {
    return (
        <>
            <Steps>
                <li>
                    <Page href={page}>Create an app at Slack</Page>. Everything is filled in
                    already, so only pick your workspace.
                </li>
                <li>
                    Under “OAuth &amp; Permissions”, install it to your workspace and allow it. An
                    admin may have to approve it.
                </li>
                <li>
                    Copy the user token from the same page below. It starts with <code>xoxp-</code>.
                </li>
            </Steps>
            <Fact>It reads and sends messages as you.</Fact>
        </>
    );
}

function GoogleMaps({ page }: { page: string }) {
    return (
        <>
            <Steps>
                <li>
                    Turn on{' '}
                    <Page href="https://console.cloud.google.com/apis/library/mapstools.googleapis.com">
                        Maps Experience agent tools
                    </Page>{' '}
                    in a project at Google Cloud. The project needs billing.
                </li>
                <li>
                    <Page href={page}>Create an API key</Page> and restrict it to that service.
                </li>
                <li>Copy it below.</li>
            </Steps>
            <Fact>
                Google charges you above its free monthly limit, so your nanos ask before each use
                until you always allow a tool. Google doesn’t allow this with models that train on
                what they’re sent, as some free ones do.
            </Fact>
        </>
    );
}

function KeyPage({ app: { sign_in, token_page: page, key_about: about } }: { app: App }) {
    return (
        page && (
            <div className="space-y-3">
                <Fact>
                    Get {sign_in === 'token' ? 'a token' : 'an API key'} from{' '}
                    <Page href={page}>{page.replace('https://', '').split('?')[0]}</Page>. Give it
                    access to only what your nanos need.
                </Fact>
                {about && <p className="text-body-sm">{about}</p>}
            </div>
        )
    );
}
