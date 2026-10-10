## Steps

1. Open the image on this page and look at the signer's handle name.
2. Open the notice account and look at the posted notice code.
3. Compare it with the expected notice code. If they are the same, the image was signed by the owner of that account. If they differ, or no code is posted, it is no clue.
4. Public verification sites (such as Content Credentials Verify) show "Valid (not tampered, but the signer is not vouched for)". Check tampering (the binding between image and signature) there.
5. For an output made under a grant (the principal rights holder's name appears in the record), also check the principal rights holder's notice account for a revocation notice. There is no central mechanism that announces revocations.

## What the notice code is

A 28-character code (`NRSD-` plus 20 characters) derived from the user's signing key (the public key of the personal root certificate). The user posts it in the profile or a pinned post of the notice account. The computation is described in Basic Design chapter 2, 2.4; the JavaScript on this page and the app compute it the same way (test vectors under [Schema and test vectors](/schema/)).

## About impersonation

Nobody can prevent someone from overwriting a C2PA signature with their own. This system lines up the clues (notice code, invisible watermark, timestamp, ingredient history, original) and does not judge.
