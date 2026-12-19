export function View({ title }: Props) {
	const value = { new_shorthand };
	const object = { new_key: 1 };
	inner: for (const item of items) {
		break inner;
	}
	return <a title={value}>run</a>;
}
