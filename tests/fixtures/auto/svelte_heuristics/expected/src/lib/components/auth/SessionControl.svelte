<script lang="ts">
	import {
		type AuthState,
		logout,
		sessionRole,
		sessionUsername,
	} from "#lib/api/auth/session.ts";

	let { auth }: Props = $props();

	const username = $derived(sessionUsername(auth));
</script>

<p>
	{variant === "login" ? "Signed in as" : "Account"}
	<strong>{username}</strong>
</p>

<style>
	.username {
		font-weight: 600;
		overflow-wrap: anywhere;
	}

</style>