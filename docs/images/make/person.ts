/** Someone who uses Nanocrew without a browser: what the pages send, sent from here. */
export default class Person {
    private cookies = new Map<string, string>();

    constructor(private readonly address: string) {}

    /** For a browser that should be logged in as them. */
    get cookieList(): { name: string; value: string }[] {
        return [...this.cookies].map(([name, value]) => ({ name, value }));
    }

    /** What the server gives a page. Some of it comes only when the page asks for it by name. */
    async props<T>(path: string, asked?: string): Promise<T> {
        const html = await (await this.send('GET', path)).text();
        const json = /<script[^>]*data-page[^>]*>(.*?)<\/script>/s.exec(html)?.[1];

        if (!json) {
            throw new Error(`${path} isn’t a page of the app.`);
        }

        const page = JSON.parse(json) as { component: string; version: string; props: T };

        if (!asked) {
            return page.props;
        }

        const answer = await this.send('GET', path, undefined, {
            'x-inertia': 'true',
            'x-inertia-version': page.version,
            'x-inertia-partial-component': page.component,
            'x-inertia-partial-data': asked,
        });

        return ((await answer.json()) as { props: T }).props;
    }

    async ask<T>(path: string): Promise<T> {
        return (await this.send('POST', path, {})).json() as Promise<T>;
    }

    /** Gives back where it leads to. */
    async post(path: string, body: object = {}, method = 'POST'): Promise<string> {
        const answer = await this.send(method, path, body);

        return answer.headers.get('location') ?? '';
    }

    private async send(
        method: string,
        path: string,
        body?: object,
        headers = {},
    ): Promise<Response> {
        const token = decodeURIComponent(this.cookies.get('XSRF-TOKEN') ?? '');
        const answer = await fetch(new URL(path, this.address), {
            method,
            redirect: 'manual',
            headers: {
                ...headers,
                cookie: [...this.cookies].map(([name, value]) => `${name}=${value}`).join('; '),
                ...(body && {
                    accept: 'application/json',
                    'content-type': 'application/json',
                    'x-xsrf-token': token,
                }),
            },
            body: body && JSON.stringify(body),
        });

        for (const cookie of answer.headers.getSetCookie()) {
            const [pair = ''] = cookie.split(';');
            const at = pair.indexOf('=');
            this.cookies.set(pair.slice(0, at), pair.slice(at + 1));
        }

        if (answer.status >= 400) {
            throw new Error(`${method} ${path} answered ${answer.status}: ${await answer.text()}`);
        }

        return answer;
    }
}
