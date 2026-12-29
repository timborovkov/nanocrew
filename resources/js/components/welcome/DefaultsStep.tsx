import ModelJobs from '@/components/models/ModelJobs';
import WelcomeStep from '@/components/welcome/WelcomeStep';
import type { WelcomeProps } from '@/lib/setup';

/** Shows which model does what, already filled in from what they connected. */
export default function DefaultsStep(props: WelcomeProps) {
    const { step, steps, connections, pictureModel } = props;

    return (
        <WelcomeStep
            step={step}
            steps={steps}
            title="What your models do"
            about={<p>All set from what you connected. Pick one to change it, or just go on.</p>}
            done
        >
            <ModelJobs connections={connections} pictureModel={pictureModel} picks />
        </WelcomeStep>
    );
}
