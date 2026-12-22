import { Form, Head } from '@inertiajs/react';

import Field from '@/components/Field';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';

export default function Create() {
    return (
        <div className="flex h-full flex-col">
            <Head title="New nano" />
            <PageHeader>
                <h1 className="text-heading3 font-medium">New nano</h1>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <Form action="/nanos" method="post" className="mx-auto max-w-lg space-y-5">
                    {({ errors, processing }) => (
                        <>
                            <Field label="Name" error={errors.name}>
                                {(control) => (
                                    <Input
                                        {...control}
                                        name="name"
                                        size="lg"
                                        maxLength={60}
                                        required
                                        placeholder="Pip"
                                    />
                                )}
                            </Field>
                            <Field label="Job" error={errors.job}>
                                {(control) => (
                                    <Textarea
                                        {...control}
                                        name="job"
                                        rows={5}
                                        maxLength={4000}
                                        required
                                        placeholder="Turn my rough notes into tidy Markdown files."
                                    />
                                )}
                            </Field>
                            <Button type="submit" size="lg" disabled={processing}>
                                Create nano
                            </Button>
                        </>
                    )}
                </Form>
            </div>
        </div>
    );
}
