
    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function clearOfflineOrgError() {
      document.getElementById('offline-org-error').classList.add('hidden');
    }

    function requireOfflineOrg() {
      const orgInput = document.getElementById('offline-org-name');
      const orgError = document.getElementById('offline-org-error');
      const org = orgInput.value.trim();
      if (!org) {
        orgError.classList.remove('hidden');
        orgInput.focus();
        return null;
      }
      orgError.classList.add('hidden');
      return org;
    }

    function closeOfflineModal() {
      document.getElementById('offline-modal-backdrop').classList.add('hidden');
    }

    function closeOfflineModalAndFocusResponse() {
      closeOfflineModal();
      document.getElementById('response-code').focus();
    }

    function showOfflineModal(bodyHtml, footerHtml) {
      document.getElementById('offline-modal-body').innerHTML = bodyHtml;
      document.getElementById('offline-modal-footer').innerHTML = footerHtml;
      document.getElementById('offline-modal-backdrop').classList.remove('hidden');
    }

    function openRequestReadyModal() {
      showOfflineModal(
        `<div class="flex items-start gap-gutter-md">
          <div class="w-10 h-10 rounded-full bg-light-surface-variant border border-light-outline-variant text-light-primary flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]">task_alt</span></div>
          <div class="flex flex-col gap-1.5">
            <h2 class="font-headline text-title-md text-light-on-surface">Activation Request Ready</h2>
            <p class="font-body text-body-md text-light-on-surface-variant">Your activation request has been generated. Send this request code or exported file to the ClearVault team to receive your activation response.</p>
          </div>
        </div>`,
        `<button type="button" data-on-click="closeOfflineModal()" class="h-10 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md">Done</button>
         <button type="button" data-on-click="copyRequestCode(); closeOfflineModal();" class="h-10 inline-flex items-center gap-1.5 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm"><span class="material-symbols-outlined text-[16px]">content_copy</span><span>Copy Code</span></button>`
      );
    }

    function generateRequestCode() {
      const org = requireOfflineOrg();
      if (!org) return;
      const orgTag = org.replace(/[^a-zA-Z0-9]/g, '').substring(0, 4).toUpperCase().padEnd(4, 'X');
      const suffix = Math.random().toString(16).substring(2, 6).toUpperCase();
      document.getElementById('request-code-display').textContent = `CVCA-REQ-${orgTag}-72C1-${suffix}`;
      document.getElementById('request-org-display').textContent = org;
      document.getElementById('request-output-box').classList.remove('hidden');
      openRequestReadyModal();
    }

    function exportRequestFile() {
      const org = requireOfflineOrg();
      if (!org) return;
      showToast(`Request file prepared for ${org}`);
      openRequestReadyModal();
    }

    function copyRequestCode() {
      const code = document.getElementById('request-code-display').textContent;
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(code).catch(() => {});
      }
      showToast('Request code copied to clipboard');
    }

    function activateOffline() {
      const org = requireOfflineOrg();
      if (!org) return;
      const val = document.getElementById('response-code').value.trim();
      const err = document.getElementById('offline-error');
      err.classList.add('hidden');
      if (!val || val.length < 8) {
        showOfflineModal(
          `<div class="flex items-start gap-gutter-md">
            <div class="w-10 h-10 rounded-full bg-red-50 border border-red-200 text-red-700 flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]">error</span></div>
            <div class="flex flex-col gap-1.5">
              <h2 class="font-headline text-title-md text-light-on-surface">Invalid Activation Response</h2>
              <p class="font-body text-body-md text-light-on-surface-variant">The activation response code could not be verified. Please check the code supplied by the ClearVault team.</p>
            </div>
          </div>`,
          `<button type="button" data-on-click="closeOfflineModal()" class="h-10 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md">Cancel</button>
           <button type="button" data-on-click="closeOfflineModalAndFocusResponse()" class="h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Try Again</button>`
        );
        return;
      }
      showOfflineModal(
        `<div class="flex flex-col gap-gutter-md">
          <div class="flex items-start gap-gutter-md">
            <div class="w-10 h-10 rounded-full bg-light-secondary-container text-light-secondary flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[24px]">check_circle</span></div>
            <div class="flex flex-col gap-1">
              <h2 class="font-headline text-title-md text-light-on-surface">Licence Activated Successfully</h2>
              <p class="font-body text-body-md text-light-on-surface-variant">ClearVault CA has been successfully activated for your organisation.</p>
            </div>
          </div>
          <div class="rounded border border-light-outline-variant bg-light-surface-container-low divide-y divide-light-outline-variant">
            <div class="px-3.5 py-2.5 flex items-center justify-between gap-2"><span class="font-body text-body-sm text-light-on-surface-variant">Organisation Name</span><span class="font-label text-label-sm text-light-on-surface">${org.replace(/</g, '&lt;')}</span></div>
            <div class="px-3.5 py-2.5 flex items-center justify-between gap-2"><span class="font-body text-body-sm text-light-on-surface-variant">Licence Type</span><span class="font-label text-label-sm text-light-on-surface">Lifetime</span></div>
            <div class="px-3.5 py-2.5 flex items-center justify-between gap-2"><span class="font-body text-body-sm text-light-on-surface-variant">Status</span><span class="inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full bg-light-secondary-container text-light-on-secondary-container font-label text-label-sm">Active</span></div>
          </div>
        </div>`,
        `<a href="licence_management.html" class="h-10 inline-flex items-center px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Continue to ClearVault CA</a>`
      );
    }

    function showToast(message) {
      const toast = document.getElementById('offline-toast');
      document.getElementById('offline-toast-msg').textContent = message;
      toast.classList.remove('hidden');
      clearTimeout(window._toastTimer);
      window._toastTimer = setTimeout(() => toast.classList.add('hidden'), 3200);
    }
  
    // cvMenuListener
    document.addEventListener('click', (e) => {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      if (menu && btn && !menu.classList.contains('hidden') && !menu.contains(e.target) && !btn.contains(e.target)) {
        menu.classList.add('hidden');
        btn.setAttribute('aria-expanded', 'false');
      }
    });
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        const menu = document.getElementById('app-menu-dropdown');
        const btn = document.getElementById('app-menu-btn');
        if (menu && btn && !menu.classList.contains('hidden')) {
          menu.classList.add('hidden');
          btn.setAttribute('aria-expanded', 'false');
        }
      }
    });
  