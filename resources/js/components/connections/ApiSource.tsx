import { useHttp } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import type { ApiPreview, Source } from '@/lib/apis';

interface Props {
    onRead: (source: Source, preview: ApiPreview) => void;
}

/** Asks for the description of an API, by its address or as text. */
export default function ApiSource({ onRead }: Props) {
    const [pasting, setPasting] = useState(false);
    const [problem, setProblem] = useState<string>();
    const form = useHttp<{ place: string; text: string }, ApiPreview>({ place: '', text: '' });
    const { data, setData, errors, processing } = form;

    function read(event: FormEvent) {
        event.preventDefault();
        setProblem(undefined);

        const source: Source = pasting ? { text: data.text } : { place: data.place };
        form.transform(() => source);
        form.post('/settings/connections/apis/preview', {
            onSuccess: (preview) => onRead(source, preview),
        }).catch(() => setProblem('That didn’t work. Check your connection and try again.'));
    }

    return (
        <form onSubmit={read} className="space-y-4">
            {pasting ? (
                <Field
                    label="Description"
                    hint="All of the OpenAPI file, in JSON or YAML."
                    error={errors.text}
                >
                    {(control) => (
                        <Textarea
                            {...control}
                            value={data.text}
                            className="max-h-80 min-h-40 font-mono"
                            autoComplete="off"
                            spellCheck={false}
                            maxLength={3_000_000}
                            required
                            onChange={(event) => setData('text', event.target.value)}
                        />
                    )}
                </Field>
            ) : (
                <Field
                    label="Address of the description"
                    hint="An OpenAPI file, in JSON or YAML. The API’s documentation usually links to it."
                    error={errors.place}
                >
                    {(control) => (
                        <Input
                            {...control}
                            value={data.place}
                            inputMode="url"
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="https://api.example.com/openapi.json"
                            maxLength={2000}
                            required
                            onChange={(event) => setData('place', event.target.value)}
                        />
                    )}
                </Field>
            )}
            <Problem text={problem} />
            <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Reading' : 'Read it'}
                </Button>
                <Button type="button" variant="ghost" onClick={() => setPasting(!pasting)}>
                    {pasting ? 'Enter an address instead' : 'Paste it instead'}
                </Button>
            </div>
        </form>
    );
}
