import { Component } from 'react';
import type { ReactNode } from 'react';

interface Props {
    /** What it draws. Something new gets a new try. */
    of: unknown;
    otherwise: ReactNode;
    children: ReactNode;
}

interface State {
    of: unknown;
    failed: boolean;
}

/** Keeps something that can't be drawn from taking the rest of the page with it. */
export default class Attempt extends Component<Props, State> {
    override state: State = { of: this.props.of, failed: false };

    static getDerivedStateFromProps({ of }: Props, state: State): State | null {
        return of === state.of ? null : { of, failed: false };
    }

    static getDerivedStateFromError(): Partial<State> {
        return { failed: true };
    }

    override render() {
        return this.state.failed ? this.props.otherwise : this.props.children;
    }
}
