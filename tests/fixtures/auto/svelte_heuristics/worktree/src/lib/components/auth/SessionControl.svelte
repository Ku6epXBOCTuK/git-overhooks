<script lang="ts">
	import {
		type AuthState,
		logout,
		sessionRole,
		sessionUsername,
	} from "#lib/api/auth/session.ts";

	let { auth }: Props = $props();

	const username = $derived(sessionUsername(auth));
	const role = $derived(sessionRole(auth));
	let leaving = $state(false);
</script>

<p>
	{variant === "login" ? "Signed in as" : "Account"}
	<strong>{username}</strong>
</p>
{#if role !== null}
	<span class="role" data-testid="session-role">{role}</span>
{/if}

<style>
	.username {
		font-weight: 600;
		overflow-wrap: anywhere;
	}

	.role {
		font-size: var(--ui-fs-xs);
		color: var(--ui-fg-muted);
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}
</style>