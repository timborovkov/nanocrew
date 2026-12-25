import { useHttp, usePage } from '@inertiajs/react';
import { FileUpIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import CopyPrompt from '@/components/imports/CopyPrompt';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';
import { refuseFiles } from '@/lib/imports';
import type { ImportPreview } from '@/lib/imports';
import type { SharedProps } from '@/lib/types';

interface Props {
    prompt: string;
    onRead: (files: File[], preview: ImportPreview) => void;
}

/** How to get the setup out of another app, and where it goes in. */
export default function ImportSource({ prompt, onRead }: Props) {
    const { space } = usePage<SharedProps>().props;
    const [pasting, setPasting] = useState(false);
    const [problem, setProblem] = useState<string>();
    const form = useHttp<{ space_id: number; files: File[] }, ImportPreview>({
        space_id: space.id,
        files: [],
    });
    const errors: Partial<Record<string, string>> = form.errors;

    function read(files: File[]) {
        const refused = refuseFiles(files);
        setProblem(refused);

        if (refused || files.length === 0) {
            return;
        }

        form.transform(() => ({ space_id: space.id, files }));
        form.post('/import/preview', {
            onSuccess: (preview) => onRead(files, preview),
        }).catch(() => setProblem('That didn’t work. Check your connection and try again.'));
    }

    return (
        <ol className="space-y-8">
            <li className="space-y-3">
                <h2 className="text-body-lg font-medium">1. Ask one of your bots</h2>
                <p className="text-body text-muted-foreground">
                    Copy this prompt and send it to any of your Grok Bots. It asks the others and
                    writes everything into one .zip, without passwords or keys.
                </p>
                <CopyPrompt prompt={prompt} />
            </li>
            <li className="space-y-3">
                <h2 className="text-body-lg font-medium">2. Bring what it made</h2>
                <p className="text-body text-muted-foreground">
                    You see everything that’s in it first. Nothing is made before you say so.
                </p>
                {pasting ? (
                    <Paste processing={form.processing} onRead={read} />
                ) : (
                    <ChooseFiles processing={form.processing} onRead={read} />
                )}
                <Problem text={problem ?? Object.values(errors)[0]} />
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
            </li>
        </ol>
    );
}

interface ReadProps {
    processing: boolean;
    onRead: (files: File[]) => void;
}

function ChooseFiles({ processing, onRead }: ReadProps) {
    const input = useRef<HTMLInputElement>(null);

    return (
        <>
            <input
                ref={input}
                type="file"
                multiple
                accept=".zip,.json,.md,.txt"
                aria-label="Files to import"
                className="hidden"
                onChange={(event) => {
                    onRead([...(event.target.files ?? [])]);
                    // Choosing the same file again should count as a change...
                    event.target.value = '';
                }}
            />
            <Button size="lg" disabled={processing} onClick={() => input.current?.click()}>
                <FileUpIcon />
                {processing ? 'Reading' : 'Choose the .zip or the files'}
            </Button>
        </>
    );
}

function Paste({ processing, onRead }: ReadProps) {
    const [text, setText] = useState('');

    function read(event: FormEvent) {
        event.preventDefault();
        onRead([new File([text], 'Pasted reply', { type: 'text/plain' })]);
    }

    return (
        <form onSubmit={read} className="space-y-3">
            <Field label="The bot’s reply" hint="All of it. Text around it doesn’t matter.">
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
