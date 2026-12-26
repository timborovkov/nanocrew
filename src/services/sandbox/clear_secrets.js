// Called with how long to wait, in `signing_in.rs`.
async (patience) => {
    const secrets = (root) =>
        [...root.querySelectorAll('*')].flatMap((one) => [
            ...(one instanceof HTMLInputElement &&
            one.value &&
            (one.type === 'password' || one.hasAttribute('data-nanocrew-secret'))
                ? [one]
                : []),
            ...(one.shadowRoot ? secrets(one.shadowRoot) : []),
        ]);
    const until = Date.now() + patience;

    while (secrets(document).length && Date.now() < until)
        await new Promise((done) => setTimeout(done, 100));

    for (const one of secrets(document)) {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(one, '');
        one.dispatchEvent(new Event('input', { bubbles: true }));
    }
};
