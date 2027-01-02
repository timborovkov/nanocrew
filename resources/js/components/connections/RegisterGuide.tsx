import type { ReactNode } from 'react';

import CopyLine from '@/components/CopyLine';
import { Fact, Page, Steps } from '@/components/connections/GuideParts';
import { slackAppPage } from '@/lib/registrars';
import type { Registrar } from '@/lib/registrars';

const GOOGLE = 'https://console.cloud.google.com';
const GOOGLE_PERSONAL = `${GOOGLE}/auth/overview/personal?apis=ws,wsmcp,tasksmcp&clientType=web&isAgent=true`;
const GOOGLE_APIS = `${GOOGLE}/flows/enableapi?apiid=${[
    'calendar-json.googleapis.com',
    'calendarmcp.googleapis.com',
    'gmail.googleapis.com',
    'gmailmcp.googleapis.com',
    'drive.googleapis.com',
    'drivemcp.googleapis.com',
].join(',')}`;

const MICROSOFT =
    'https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade';

interface Props {
    registrar: Registrar;
    redirectAddress: string;
    /** Whether more than one account will sign in with it. */
    several: boolean;
}

/** How to register an app at a company, step by step. */
export default function RegisterGuide({ registrar, redirectAddress, several }: Props) {
    const redirect = <CopyLine label="Redirect address" text={redirectAddress} />;

    switch (registrar.id) {
        case 'google':
            return several ? (
                <GoogleForSeveral scopes={registrar.scopes} redirect={redirect} />
            ) : (
                <GoogleForOne redirect={redirect} />
            );
        case 'microsoft':
            return <Microsoft scopes={registrar.scopes} redirect={redirect} />;
        case 'slack':
            return <Slack page={slackAppPage(registrar, redirectAddress)} />;
        case 'hubspot':
            return <HubSpot redirect={redirect} />;
        case 'asana':
            return <Asana redirect={redirect} />;
        default:
            return redirect;
    }
}

function GoogleForOne({ redirect }: { redirect: ReactNode }) {
    return (
        <>
            <Steps>
                <li>
                    Open <Page href={GOOGLE_PERSONAL}>Google’s page for a personal app</Page> with
                    the Google account your nanos should use. Pick a project or make one, and give
                    the app a name.
                </li>
                <li>
                    Under “Authorized redirect URIs”, add this address:
                    {redirect}
                </li>
                <li>
                    Leave “Use this client for an AI-powered agent” on, agree to Google’s policy and
                    continue.
                </li>
                <li>Copy the client ID and secret below. Google shows the secret only once.</li>
            </Steps>
            <Fact>
                Only the Google account that makes the app can sign in with it. It doesn’t expire,
                and Google shows no warnings.
            </Fact>
        </>
    );
}

function GoogleForSeveral({ scopes, redirect }: { scopes: string[]; redirect: ReactNode }) {
    return (
        <>
            <Steps>
                <li>
                    <Page href={GOOGLE_APIS}>Turn on the APIs</Page> of Calendar, Gmail and Drive.
                    Pick a project or make one, and stay in it for the other steps.
                </li>
                <li>
                    Fill in <Page href={`${GOOGLE}/auth/branding`}>the app’s name and email</Page>.
                    As the audience, pick “Internal” if everyone has an account in your Google
                    Workspace, and “External” otherwise.
                </li>
                <li>
                    Under <Page href={`${GOOGLE}/auth/scopes`}>Data Access</Page>, choose “Add or
                    remove scopes”, paste these, add them to the table, update and save:
                    <CopyLine label="Scopes" text={scopes.join(', ')} />
                </li>
                <li>
                    If it’s external, choose “Publish app” under{' '}
                    <Page href={`${GOOGLE}/auth/audience`}>Audience</Page>. While it says “Testing”,
                    everyone has to sign in again after 7 days.
                </li>
                <li>
                    <Page href={`${GOOGLE}/auth/clients/create`}>Create a client</Page> of the type
                    “Web application”. Turn on “Use this client for an AI-powered agent”, and add
                    this address under “Authorized redirect URIs”:
                    {redirect}
                </li>
                <li>Copy the client ID and secret below. Google shows the secret only once.</li>
            </Steps>
            <Fact>
                With an external app, Google warns people that it hasn’t verified it. That’s
                expected, because it’s your own, and they can go on from there. Up to 100 people can
                sign in to an app like that.
            </Fact>
        </>
    );
}

function Microsoft({ scopes, redirect }: { scopes: string[]; redirect: ReactNode }) {
    return (
        <>
            <Steps>
                <li>
                    Open <Page href={MICROSOFT}>App registrations</Page> at Microsoft and choose
                    “New registration”. With a private account, Microsoft first asks you to{' '}
                    <Page href="https://azure.microsoft.com/free">sign up for Azure</Page>, which
                    takes a payment card.
                </li>
                <li>
                    Give it a name. As the account types, pick “Any Entra ID Tenant + Personal
                    Microsoft accounts”. With any other, nobody can sign in here.
                </li>
                <li>
                    As the redirect URI, pick “Web”, enter this address and register the app:
                    {redirect}
                </li>
                <li>
                    Under “API permissions”, add a permission, choose “Microsoft Graph” and then
                    “Delegated permissions”, and tick each of these:
                    <CopyLine label="Permissions" text={scopes.join(', ')} />
                </li>
                <li>
                    Under “Certificates & secrets”, make a client secret. Copy what’s under “Value”
                    below, not its ID. Microsoft shows it only once.
                </li>
                <li>
                    Under “Overview”, copy the “Application (client) ID” below. It isn’t the object
                    ID.
                </li>
            </Steps>
            <Fact>
                A secret lasts up to two years. After that, make a new one and enter it here. Many
                companies only let an admin approve an app. They can do that on its page under “API
                permissions”, with “Grant admin consent”.
            </Fact>
        </>
    );
}

function Slack({ page }: { page: string }) {
    return (
        <>
            <Steps>
                <li>
                    <Page href={page}>Create the app at Slack</Page>. Everything is filled in
                    already, so only pick your workspace. An admin may have to approve it.
                </li>
                <li>
                    Under “Basic Information”, find “App Credentials” and copy the client ID and
                    secret below.
                </li>
            </Steps>
            <Fact>It works for everyone in that workspace.</Fact>
        </>
    );
}

function HubSpot({ redirect }: { redirect: ReactNode }) {
    return (
        <Steps>
            <li>
                Open <Page href="https://app.hubspot.com/l/mcp-auth-apps/">MCP Connectors</Page> at
                HubSpot and choose “Create MCP connector”.
            </li>
            <li>
                Give it a name and this redirect URL, then create it:
                {redirect}
            </li>
            <li>Copy the client ID and secret from its page below.</li>
        </Steps>
    );
}

function Asana({ redirect }: { redirect: ReactNode }) {
    return (
        <Steps>
            <li>
                Open <Page href="https://app.asana.com/0/my-apps">your apps at Asana</Page>, choose
                “Create new app” and pick the type “MCP app”.
            </li>
            <li>
                Under “OAuth”, add this redirect URL:
                {redirect}
            </li>
            <li>
                Under “Manage distribution”, pick the workspaces that may use it, or any workspace,
                and save.
            </li>
            <li>Copy the client ID and secret from “OAuth” below.</li>
        </Steps>
    );
}
