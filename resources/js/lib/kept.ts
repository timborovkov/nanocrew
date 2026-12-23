/** For a browser that keeps nothing. Then it lasts as long as the page. */
const here = new Map<string, string>();

type Place = 'localStorage' | 'sessionStorage';

/** What this browser keeps, or this tab. Someone may have turned that off, and then even looking fails. */
export function kept(place: Place, name: string): string | null {
    const id = `${place}:${name}`;

    try {
        return globalThis[place].getItem(name) ?? here.get(id) ?? null;
    } catch {
        return here.get(id) ?? null;
    }
}

export function keep(place: Place, name: string, value: string): void {
    const id = `${place}:${name}`;

    try {
        globalThis[place].setItem(name, value);
        here.delete(id);
    } catch {
        here.set(id, value);
    }
}
