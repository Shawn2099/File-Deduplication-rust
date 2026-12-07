
    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function hideAllStates() {
      ['state-loading', 'state-invalid', 'state-offline-error', 'state-success'].forEach((id) => {
        document.getElementById(id).classList.add('hidden');
      });
    }

    function closeModal() {
      document.getElementById('activation-modal-backdrop').classList.add('hidden');
    }

    function closeModalAndFocusKey() {
      closeModal();
      document.getElementById('licence-key').focus();
    }

    function hideOnlineOrgError() {
      document.getElementById('online-org-error').classList.add('hidden');
    }

    function showModal(bodyHtml, footerHtml) {
      document.getElementById('activation-modal-body').innerHTML = bodyHtml;
      document.getElementById('activation-modal-footer').innerHTML = footerHtml;
      document.getElementById('activation-modal-backdrop').classList.remove('hidden');
    }

    function activateLicence() {
      const orgInput = document.getElementById('org-name');
      const orgError = document.getElementById('online-org-error');
      const org = orgInput.value.trim();
      if (!org) {
        orgError.classList.remove('hidden');
        orgInput.focus();
        return;
      }
      orgError.classList.add('hidden');
      const key = document.getElementById('licence-key').value.trim();
      hideAllStates();
      document.getElementById('state-loading').classList.remove('hidden');

      setTimeout(() => {
        hideAllStates();
        if (!key || key.length < 8) {
          showModal(
            `<div class="flex items-start gap-gutter-md">
              <div class="w-10 h-10 rounded-full bg-red-50 border border-red-200 text-red-700 flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]">error</span></div>
              <div class="flex flex-col gap-1.5">
                <h2 class="font-headline text-title-md text-light-on-surface">Invalid Licence Key</h2>
                <p class="font-body text-body-md text-light-on-surface-variant">The licence key you entered could not be verified. Please check the key and try again.</p>
              </div>
            </div>`,
            `<button type="button" data-on-click="closeModal()" class="h-10 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md">Cancel</button>
             <button type="button" data-on-click="closeModalAndFocusKey()" class="h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Try Again</button>`
          );
        } else if (key.toUpperCase() === 'OFFLINE') {
          showModal(
            `<div class="flex items-start gap-gutter-md">
              <div class="w-10 h-10 rounded-full bg-amber-50 border border-amber-200 text-amber-700 flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]">wifi_off</span></div>
              <div class="flex flex-col gap-1.5">
                <h2 class="font-headline text-title-md text-light-on-surface">No Internet Connection</h2>
                <p class="font-body text-body-md text-light-on-surface-variant">ClearVault could not connect to the activation server. Check your internet connection and try again, or use offline activation.</p>
              </div>
            </div>`,
            `<button type="button" data-on-click="closeModal()" class="h-10 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md">Cancel</button>
             <a href="offline_activation.html" class="h-10 inline-flex items-center px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-primary hover:bg-light-surface-variant font-label text-label-sm">Offline Activation</a>
             <button type="button" data-on-click="closeModal(); activateLicence();" class="h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Retry</button>`
          );
        } else if (key.toUpperCase() === 'USED') {
          showModal(
            `<div class="flex items-start gap-gutter-md">
              <div class="w-10 h-10 rounded-full bg-amber-50 border border-amber-200 text-amber-700 flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]">devices</span></div>
              <div class="flex flex-col gap-1.5">
                <h2 class="font-headline text-title-md text-light-on-surface">Licence Already Activated</h2>
                <p class="font-body text-body-md text-light-on-surface-variant">This licence is already associated with another computer. Please contact the ClearVault team for assistance.</p>
              </div>
            </div>`,
            `<button type="button" data-on-click="closeModal()" class="h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Contact Support</button>`
          );
        } else {
          showModal(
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
      }, 600);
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
  