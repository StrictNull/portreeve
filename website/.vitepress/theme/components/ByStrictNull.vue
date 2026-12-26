<!-- Says who makes this, above the name on the front page. Trueline and rivvet have the same line. -->
<template>
  <a class="by-strictnull" href="https://strictnull.dev">
    by
    <svg viewBox="0 0 22 22" aria-hidden="true">
      <path
        fill="currentColor"
        d="M0 0h6v6H0zM8 0h6v6H8zM16 0h6v6h-6zM0 8h6v6H0zM8 8h6v6H8zM0 16h6v6H0zM8 16h6v6H8zM16 16h6v6h-6z"
      />
      <path fill="none" stroke="currentColor" d="M16.5 8.5h5v5h-5z" />
    </svg>
    <strong>StrictNull</strong>
  </a>
</template>

<style scoped>
.by-strictnull {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 24px;
  margin-bottom: 12px;
  color: var(--vp-c-text-1);
}

.by-strictnull svg {
  width: 16px;
  height: 16px;
}

.by-strictnull:hover strong {
  text-decoration: underline;
  text-underline-offset: 4px;
}
</style>
