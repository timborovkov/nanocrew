import { useHttp, usePage } from '@inertiajs/react';
import { FileUpIcon, FolderUpIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { ChangeEvent, FormEvent, ReactNode } from 'react';

import Field from '@/components/Field';
import CopyPrompt from '@/components/imports/CopyPrompt';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';
import { Refused, areBackups, isZip, packUp } from '@/lib/folders';
import { explainUnread, refuseFiles } from '@/lib/imports';
import type { ImportPreview, Source } from '@/lib/imports';
import type { SharedProps } from '@/lib/types';
import { unzip } from '@/lib/unzip';

interface Props {
    source: Source;
    prompts: { grok_bot: string; assistant: string };
    onRead: (source: Source, files: File[], preview: ImportPreview) => void;
}

/** How to get the setup out of another app, and where it goes in. */
export default function ImportSource({ source, prompts, onRead }: Props) {
    const { space } = usePage<SharedProps>().props;
    const [problem, setProblem] = useState<string>();
    const form = useHttp<{ space_id: number; from: Source; files: File[] }, ImportPreview>({
        space_id: space.id,
        from: source,
        files: [],
    });
    const errors: Partial<Record<string, string>> = form.errors;

    function read(files: File[]) {
        const refused = refuseFiles(files);
        setProblem(refused);

        if (refused || files.length === 0) {
            return;
        }

        form.transform(() => ({ space_id: space.id, from: source, files }));
        form.post('/import/preview', {
            // They may have picked another app meanwhile...
            onSuccess: (preview) => onRead(source, files, preview),
        }).catch((error: unknown) => setProblem(explainUnread(error)));
    }

    const ways = { processing: form.processing, onRead: read, onProblem: setProblem };

    return (
        <ol className="space-y-8">
            {source === 'grok_bot' && (
                <>
                    <Step title="1. Ask one of your bots">
                        <Note>
                            Copy this prompt and send it to any of your Grok Bots. It asks the
                            others and writes everything into one .zip, without passwords or keys.
                        </Note>
                        <CopyPrompt prompt={prompts.grok_bot} />
                    </Step>
                    <Step title="2. Bring what it made">
                        <Note>{NOTHING_YET}</Note>
                        <FilesOrText {...ways} />
                    </Step>
                </>
            )}
            {source === 'assistant' && (
                <>
                    <Step title="1. Ask your assistant">
                        <Note>
                            Copy this prompt and send it to ChatGPT, Claude or any other assistant.
                            It writes down how it’s set up and what it knows about you.
                        </Note>
                        <CopyPrompt prompt={prompts.assistant} />
                    </Step>
                    <Step title="2. Bring its reply">
                        <Note>{NOTHING_YET}</Note>
                        <FilesOrText {...ways} pasteFirst />
                    </Step>
                </>
            )}
            {source === 'nanocrew' && (
                <>
                    <Step title="1. Get the file">
                        <Note>
                            Whoever has the nano opens its profile and picks Save as a file from the
                            menu there. The file ends in .nano.json.
                        </Note>
                    </Step>
                    <Step title="2. Choose it">
                        <Note>{NOTHING_YET}</Note>
                        <Pick
                            accept=".json"
                            label="A nano’s file"
                            processing={form.processing}
                            onPick={read}
                        >
                            <FileUpIcon />
                            {form.processing ? 'Reading' : 'Choose the file'}
                        </Pick>
                    </Step>
                </>
            )}
            {(source === 'openclaw' || source === 'hermes') && (
                <Homes key={source} source={source} {...ways} />
            )}
            <li className="list-none empty:hidden">
                <Problem text={problem ?? Object.values(errors)[0]} />
            </li>
        </ol>
    );
}

const NOTHING_YET = 'You see everything that’s in it first. Nothing is made before you say so.';

function Step({ title, children }: { title: string; children: ReactNode }) {
    return (
        <li className="space-y-3">
            <h2 className="text-body-lg font-medium">{title}</h2>
            {children}
        </li>
    );
}

function Note({ children }: { children: ReactNode }) {
    return <p className="text-body text-muted-foreground">{children}</p>;
}

interface WayProps {
    processing: boolean;
    onRead: (files: File[]) => void;
}

interface HomesProps extends WayProps {
    source: 'openclaw' | 'hermes';
    onProblem: (problem: string | undefined) => void;
}

const HOMES = {
    openclaw: { name: 'OpenClaw', folder: '.openclaw' },
    hermes: { name: 'Hermes', folder: '.hermes' },
};

function Homes({ source, processing, onRead, onProblem }: HomesProps) {
    const { name, folder } = HOMES[source];
    const [packing, setPacking] = useState(false);
    const isBusy = processing || packing;

    async function send(problem: string, pack: () => Promise<File[]>) {
        setPacking(true);
        onProblem(undefined);

        await pack()
            .then(onRead)
            .catch((error: unknown) =>
                onProblem(error instanceof Refused ? error.message : problem),
            )
            .finally(() => setPacking(false));
    }

    /** A .zip is opened here, so its keys and chats stay here too. Anything else goes as it is. */
    async function bring(files: File[]) {
        await send('Your browser couldn’t open that .zip. Unpack it and choose the folder.', () =>
            Promise.all(
                files.map(async (file) => (isZip(file) ? packUp(await unzip(file), source) : file)),
            ),
        );
    }

    async function choose(files: File[]) {
        if (files.length === 0) {
            return;
        }

        // Phones and some browsers have no way to choose a folder, only files...
        if (areBackups(files)) {
            await bring(files);

            return;
        }

        await send('Your browser couldn’t read that folder. Try again.', async () => [
            await packUp(
                files.map((file) => ({ path: file.webkitRelativePath || file.name, file })),
                source,
            ),
        ]);
    }

    return (
        <>
            {source === 'openclaw' && (
                <Step title="1. Save its routines">
                    <Note>
                        OpenClaw keeps them where Nanocrew can’t read them. If you have any, run
                        this first, while OpenClaw is running. It writes them into the folder.
                    </Note>
                    <pre
                        tabIndex={0}
                        aria-label="Command"
                        className="overflow-x-auto rounded-lg border p-4 font-mono text-body-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                        {'openclaw automations list --all --json > ~/.openclaw/automations.json'}
                    </pre>
                </Step>
            )}
            <Step title={source === 'openclaw' ? '2. Choose its folder' : 'Choose its folder'}>
                <Note>
                    It’s {folder} in your home folder. On a Mac, press Cmd, Shift and the full stop
                    to see it. Only instructions, memory, skills and routines are sent, and the
                    names of some files beside them, so you know what’s missing. Settings, files
                    with keys and your chats stay on your computer.
                </Note>
                <Note>
                    Its notes are sent as they are. What looks like a key or a password in them is
                    taken out on the server.
                </Note>
                <Note>{NOTHING_YET}</Note>
                <div className="flex flex-wrap items-center gap-2">
                    <Pick
                        folder
                        label={`The ${name} folder`}
                        processing={isBusy}
                        onPick={(files) => void choose(files)}
                    >
                        <FolderUpIcon />
                        {isBusy ? 'Reading' : 'Choose the folder'}
                    </Pick>
                    <Pick
                        isSecond
                        accept=".zip,.gz,.tgz,.md"
                        label={`A backup of ${name}`}
                        processing={isBusy}
                        onPick={(files) => void bring(files)}
                    >
                        Use a backup instead
                    </Pick>
                </div>
                <p className="text-body-sm text-muted-foreground">
                    From a .zip, only the same files are sent. A .tar.gz is sent whole, with the
                    keys and chats in it, and can have up to 10 MB. Nanocrew doesn’t open those. To
                    keep them here, unpack it and choose the folder.
                </p>
            </Step>
        </>
    );
}

function FilesOrText({
    processing,
    pasteFirst = false,
    onRead,
}: WayProps & { pasteFirst?: boolean }) {
    const [pasting, setPasting] = useState(pasteFirst);

    return (
        <>
            {pasting ? (
                <Paste processing={processing} onRead={onRead} />
            ) : (
                <Pick
                    accept=".zip,.json,.md,.txt"
                    label="Files to import"
                    processing={processing}
                    onPick={onRead}
                >
                    <FileUpIcon />
                    {processing ? 'Reading' : 'Choose the .zip or the files'}
                </Pick>
            )}
            <div>
                <Button
                    type="button"
                    variant="ghost"
                    className="-ml-2.5"
                    onClick={() => setPasting(!pasting)}
                >
                    {pasting ? 'Choose files instead' : 'Paste its reply instead'}
                </Button>
            </div>
        </>
    );
}

interface PickProps {
    label: string;
    processing: boolean;
    folder?: boolean;
    isSecond?: boolean;
    accept?: string;
    children: ReactNode;
    onPick: (files: File[]) => void;
}

function Pick({ label, processing, folder, isSecond, accept, children, onPick }: PickProps) {
    const input = useRef<HTMLInputElement>(null);

    function pick(event: ChangeEvent<HTMLInputElement>) {
        onPick([...(event.target.files ?? [])]);
        // Choosing the same file again should count as a change...
        event.target.value = '';
    }

    return (
        <>
            <input
                ref={input}
                type="file"
                multiple
                webkitdirectory={folder ? '' : undefined}
                accept={accept}
                aria-label={label}
                className="hidden"
                onChange={pick}
            />
            <Button
                size="lg"
                variant={isSecond ? 'ghost' : 'default'}
                disabled={processing}
                onClick={() => input.current?.click()}
            >
                {children}
            </Button>
        </>
    );
}

function Paste({ processing, onRead }: WayProps) {
    const [text, setText] = useState('');

    function read(event: FormEvent) {
        event.preventDefault();
        onRead([new File([text], 'Pasted reply', { type: 'text/plain' })]);
    }

    return (
        <form onSubmit={read} className="space-y-3">
            <Field
                label="Its reply"
                hint="All of it. Text around it doesn’t matter, and several replies can follow each other."
            >
                {(control) => (
                    <Textarea
                        {...control}
                        value={text}
                        className="max-h-80 min-h-40 font-mono"
                        autoComplete="off"
                        spellCheck={false}
                        required
                        onChange={(event) => setText(event.target.value)}
                    />
                )}
            </Field>
            <Button type="submit" size="lg" disabled={processing}>
                {processing ? 'Reading' : 'Read it'}
            </Button>
        </form>
    );
}
