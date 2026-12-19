export function View({ title }: Props) {
	const value = { old_shorthand };
	const object = { old_key: 1 };
	outer: for (const item of items) {
		break outer;
	}
	return <button title={value}>run</button>;
}
