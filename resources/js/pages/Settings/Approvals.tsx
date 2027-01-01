import { Head, Link, router, useForm } from '@inertiajs/react';
import { Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import Choice from '@/components/Choice';
import Field from '@/components/Field';
import ModeDetails from '@/components/ModeDetails';
import ModelPicker from '@/components/models/ModelPicker';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import { MODE_IDS, MODES, ruleName, ruleScope, ruleSite, toolName } from '@/lib/approvals';
import { inBackground, inTurn } from '@/lib/saves';
import { orToast } from '@/lib/toasts';
import type { ApprovalMode, MainModel, Rule } from '@/lib/types';

const RULES_URL = '/settings/approval-rules';
const SITE = 'site';
const EFFECTS = { allow: 'Allow', ask: 'Ask', block: 'Block' };

interface ListedTool {
    name: string;
    /** Whether allowing it makes a difference. */
    can_allow: boolean;
}

interface Props {
    accountApprovalMode: ApprovalMode;
    approvalModel: MainModel;
    approvalRules: Rule[];
    approvalTools: ListedTool[];
}

export default function Approvals({
    accountApprovalMode,
    approvalModel,
    approvalRules,
    approvalTools,
}: Props) {
    return (
        <>
            <Head title="Approvals" />
            <Intro>What nanos may do by themselves, and what they ask you first.</Intro>
            <ModeChoice mode={accountApprovalMode} />
            <Setting
                id="checking-model"
                title="Checking model"
                about="Checks actions on Auto, so you aren’t asked about each. Unless you pick one, it’s the model the nano uses."
            >
                <details className="mb-4 text-body-sm text-muted-foreground">
                    <summary className="w-fit cursor-pointer rounded-sm outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.5">
                        What’s sent to it, also if you pick one from another provider
                    </summary>
                    <ul className="mt-2 list-disc space-y-1 pl-5">
                        <li>What you wrote.</li>
                        <li>
                            The action, and any memory entry it deletes. The nano may have put
                            things it read in the action.
                        </li>
                        <li>The nano’s name, role and instructions.</li>
                        <li>For a routine, its instruction and what a webhook sent.</li>
                    </ul>
                </details>
                <ModelPicker
                    label="Model"
                    url="/settings/approval-model"
                    connectionId={approvalModel.connection_id}
                    model={approvalModel.name}
                    fallback="Same as the nano"
                    server={approvalModel.server}
                />
            </Setting>
            <Setting
                id="rules"
                title="Rules"
                about={
                    <>
                        These count for all your nanos. A block wins in every mode. Tools of
                        connected services have their rules in{' '}
                        <Link href="/settings/connections" className="text-link hover:underline">
                            Apps
                        </Link>
                        .
                    </>
                }
            >
                {approvalRules.length > 0 && (
                    <ul className="mb-4 space-y-3">
                        {approvalRules.map((rule) => (
                            <RuleRow
                                key={rule.id}
                                rule={rule}
                                canAllow={canAllow(approvalTools, rule)}
                            />
                        ))}
                    </ul>
                )}
                {/* One that has a rule already is changed in the list above. */}
                <AddRule
                    tools={approvalTools.filter(
                        ({ name }) =>
                            !approvalRules.some(
                                ({ kind, value }) => kind === 'tool' && value === name,
                            ),
                    )}
                />
            </Setting>
        </>
    );
}

function canAllow(tools: ListedTool[], { kind, value }: Pick<Rule, 'kind' | 'value'>): boolean {
    return kind === 'site' || tools.some(({ name, can_allow }) => name === value && can_allow);
}

function ModeChoice({ mode }: { mode: ApprovalMode }) {
    const [picked, setPicked] = useState<ApprovalMode | null>(null);

    function choose(next: ApprovalMode) {
        setPicked(next);
        inTurn((done) =>
            router.put(
                '/settings/approvals',
                { mode: next },
                {
                    ...inBackground,
                    ...orToast,
                    onFinish: () => {
                        setPicked(null);
                        done();
                    },
                },
            ),
        );
    }

    return (
        <Setting
            id="mode"
            title="When nanos ask"
            about="A nano can have its own choice, in its profile."
        >
            <div role="radiogroup" aria-labelledby="mode" className="space-y-2">
                {MODE_IDS.map((option) => (
                    <div
                        key={option}
                        className="rounded-xl border has-[input:checked]:border-ring has-[input:focus-visible]:ring-3 has-[input:focus-visible]:ring-ring/50"
                    >
                        <label className="flex cursor-pointer items-start gap-3 rounded-xl p-4 text-body hover:bg-accent">
                            <input
                                type="radio"
                                name="mode"
                                className="mt-1 accent-primary"
                                checked={(picked ?? mode) === option}
                                onChange={() => choose(option)}
                            />
                            <span>
                                <span className="block font-medium">{MODES[option].label}</span>
                                <span className="block text-muted-foreground">
                                    {MODES[option].detail}
                                </span>
                            </span>
                        </label>
                        <ModeDetails mode={option} className="pr-4 pb-4 pl-10" />
                    </div>
                ))}
            </div>
        </Setting>
    );
}

function RuleRow({ rule, canAllow }: { rule: Rule; canAllow: boolean }) {
    const url = `${RULES_URL}/${rule.id}`;
    const name = ruleName(rule);

    return (
        <li className="flex items-start gap-2 rounded-xl border p-3 pl-4">
            <div className="min-w-0 flex-1">
                <p className="text-body font-medium break-words">{name}</p>
                <p className="text-body-sm break-words text-muted-foreground">{ruleScope(rule)}</p>
            </div>
            <EffectSelect
                label={`Rule for ${name}`}
                effect={rule.effect}
                canAllow={canAllow}
                onChange={(effect) =>
                    inTurn((done) =>
                        router.patch(
                            url,
                            { effect },
                            {
                                ...inBackground,
                                ...orToast,
                                optimistic: (props) => ({
                                    approvalRules: (props.approvalRules as Rule[]).map((one) =>
                                        one.id === rule.id ? { ...one, effect } : one,
                                    ),
                                }),
                                onFinish: done,
                            },
                        ),
                    )
                }
            />
            <Button
                variant="destructive-ghost"
                size="icon"
                aria-label={`Remove the rule for ${name}`}
                onClick={() =>
                    inTurn((done) =>
                        router.delete(url, {
                            ...inBackground,
                            ...orToast,
                            optimistic: (props) => ({
                                approvalRules: (props.approvalRules as Rule[]).filter(
                                    ({ id }) => id !== rule.id,
                                ),
                            }),
                            onFinish: done,
                        }),
                    )
                }
            >
                <Trash2Icon />
            </Button>
        </li>
    );
}

interface EffectSelectProps {
    id?: string;
    label?: string;
    effect: Rule['effect'];
    canAllow: boolean;
    onChange: (effect: Rule['effect']) => void;
}

function EffectSelect({ id, label, effect, canAllow, onChange }: EffectSelectProps) {
    return (
        <Select items={EFFECTS} value={effect} onValueChange={(next) => next && onChange(next)}>
            <SelectTrigger id={id} aria-label={label} className="w-24">
                <SelectValue />
            </SelectTrigger>
            <SelectContent>
                <SelectItem value="allow" disabled={!canAllow}>
                    {EFFECTS.allow}
                </SelectItem>
                <SelectItem value="ask">{EFFECTS.ask}</SelectItem>
                <SelectItem value="block">{EFFECTS.block}</SelectItem>
            </SelectContent>
        </Select>
    );
}

function AddRule({ tools }: { tools: ListedTool[] }) {
    const [picked, setTarget] = useState(SITE);
    const target = tools.some(({ name }) => name === picked) ? picked : SITE;
    const { data, setData, transform, post, processing, errors, reset, clearErrors } = useForm<{
        value: string;
        effect: Rule['effect'];
    }>({ value: '', effect: 'block' });
    const isSite = target === SITE;
    const kind = isSite ? 'site' : 'tool';
    const value = isSite ? data.value : target;
    const allowed = canAllow(tools, { kind, value });
    const effect = allowed || data.effect !== 'allow' ? data.effect : 'block';
    const covered = isSite ? ruleSite(value, effect) : value;
    const targets = [
        { value: SITE, label: 'A site' },
        ...tools.map(({ name }) => ({ value: name, label: toolName(name) })),
    ];

    function add(event: FormEvent) {
        event.preventDefault();
        transform(() => ({ kind, value, effect }));
        post(RULES_URL, { ...inBackground, onSuccess: () => reset('value') });
    }

    return (
        <form autoComplete="off" onSubmit={add} className="space-y-3 rounded-xl border p-3">
            <div className="flex flex-wrap items-start gap-3">
                <Field label="Rule for">
                    {(control) => (
                        <Choice
                            {...control}
                            className="w-48"
                            value={target}
                            options={targets}
                            onChange={(next) => {
                                clearErrors();
                                setTarget(next);
                            }}
                        />
                    )}
                </Field>
                <Field label="What to do">
                    {(control) => (
                        <EffectSelect
                            id={control.id}
                            effect={effect}
                            canAllow={allowed}
                            onChange={(next) => setData('effect', next)}
                        />
                    )}
                </Field>
            </div>
            {isSite && (
                <Field label="Site" error={errors.value}>
                    {(control) => (
                        <Input
                            {...control}
                            value={data.value}
                            placeholder="example.com"
                            maxLength={2000}
                            autoCapitalize="none"
                            onChange={(event) => setData('value', event.target.value)}
                        />
                    )}
                </Field>
            )}
            {covered && (
                <p className="text-body-sm break-words text-muted-foreground">
                    {ruleScope({ kind, value: covered, effect })}
                </p>
            )}
            <Button type="submit" variant="secondary" disabled={processing || value.trim() === ''}>
                Add rule
            </Button>
        </form>
    );
}
