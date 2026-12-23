import { Spinner } from '@/components/ui/spinner';
import { isStarting } from '@/lib/workspace';
import type { Computer } from '@/lib/types';

const STATES = {
    on: 'On',
    starting: 'Starting',
    downloading: 'Starting',
    off: 'Asleep',
    unavailable: 'Not available',
};

export default function ComputerStatus({
    computer,
    archived,
}: {
    computer: Computer;
    archived: boolean;
}) {
    return (
        <div className="min-w-0 flex-1">
            <p className="flex items-center gap-2 text-body font-medium" role="status">
                {isStarting(computer) && <Spinner role="presentation" aria-hidden />}
                {STATES[computer.state]}
            </p>
            <p className="text-label text-muted-foreground">{about(computer, archived)}</p>
        </div>
    );
}

function about({ state, browser }: Computer, archived: boolean): string {
    if (state === 'unavailable') {
        return 'It isn’t answering. Check that Docker is running or, on Railway, that RAILWAY_SANDBOX_TOKEN is set.';
    }

    if (state === 'downloading') {
        return 'It’s downloading its software. The first time or after an update, that can take a minute or two.';
    }

    if (state === 'starting') {
        return 'This can take a minute.';
    }

    if (archived) {
        return state === 'on'
            ? 'Its nano is archived, so you can only look.'
            : 'It stays asleep while its nano is archived. Its files are kept.';
    }

    if (state === 'off') {
        return 'It wakes up when the nano needs it. Start it to see its files.';
    }

    return {
        ready: 'It has internet access and a browser.',
        offline: 'It has no internet access.',
        missing: 'It has internet access, but no browser.',
    }[browser];
}
