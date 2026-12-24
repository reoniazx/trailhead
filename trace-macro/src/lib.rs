//! Attach source locations to executed statements without maintaining line tables.
use proc_macro::TokenStream;
use quote::quote;
use syn::{
    Expr, ItemFn, Pat, Stmt, parse_macro_input, parse_quote,
    spanned::Spanned,
    visit_mut::{self, VisitMut},
};

#[proc_macro_attribute]
pub fn trace(_: TokenStream, input: TokenStream) -> TokenStream {
    let mut f = parse_macro_input!(input as ItemFn);
    Instrument.visit_block_mut(&mut f.block);
    quote!(#f).into()
}

struct Instrument;
impl VisitMut for Instrument {
    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        visit_mut::visit_block_mut(self, block);
        for stmt in std::mem::take(&mut block.stmts) {
            if matches!(stmt, Stmt::Item(_)) {
                block.stmts.push(stmt);
                continue;
            }
            // Named loop bindings are already sampled at the start of each iteration.
            if let Stmt::Expr(Expr::ForLoop(expr), _) = &stmt
                && loop_binding(&expr.pat).is_some()
            {
                block.stmts.push(stmt);
                continue;
            }
            let line = stmt.span().unwrap().line() as u32;
            let mut after = false;
            let mut value = quote!(None);
            match &stmt {
                Stmt::Local(local) if let Pat::Ident(id) = &local.pat => {
                    let name = &id.ident;
                    if matches!(
                        name.to_string().as_str(),
                        "i" | "j"
                            | "k"
                            | "n"
                            | "d"
                            | "h"
                            | "reverse"
                            | "weighted"
                            | "step_cost"
                            | "steps"
                            | "v"
                            | "len"
                            | "speed"
                            | "pref"
                            | "delta"
                            | "next"
                            | "reached"
                            | "group"
                            | "penalty"
                            | "relative"
                            | "t"
                            | "score"
                            | "entry"
                            | "exit"
                            | "mid"
                            | "occupied"
                            | "offset"
                            | "w"
                            | "lo"
                            | "hi"
                            | "sample"
                    ) {
                        after = true;
                        value = quote!(Some((stringify!(#name), &#name as &dyn std::fmt::Debug)));
                    }
                }
                Stmt::Expr(Expr::Assign(a), Some(_)) => {
                    let lhs = &a.left;
                    // Read only plain scalar slots. Never re-run an index expression
                    // with side effects or format a whole map-sized vector.
                    match &**lhs {
                        Expr::Index(index)
                            if matches!(&*index.expr, Expr::Path(_))
                                && matches!(&*index.index, Expr::Path(_)) =>
                        {
                            let base = &index.expr;
                            let key = &index.index;
                            let probe = parse_quote!(crate::trace::slot(#line, stringify!(#base), #key, &#lhs););
                            block.stmts.extend([stmt, probe]);
                            continue;
                        }
                        Expr::Field(field) if matches!(&field.member, syn::Member::Named(m) if m == "pos" || m == "vel" || m == "found") =>
                        {
                            after = true;
                            value = quote!(Some((stringify!(#lhs), &#lhs as &dyn std::fmt::Debug)));
                        }
                        _ => {}
                    }
                }
                Stmt::Expr(Expr::MethodCall(call), _)
                    if call.method == "push"
                        && matches!(&*call.receiver, Expr::Field(f) if matches!(&f.member, syn::Member::Named(m) if m == "seen")) =>
                {
                    block.stmts.push(stmt);
                    block
                        .stmts
                        .push(parse_quote!(crate::trace::visit(#line, p.seen.len(), i);));
                    continue;
                }
                _ => {}
            }
            let probe = parse_quote!(crate::trace::hit(#line, #value););
            if after {
                block.stmts.extend([stmt, probe]);
            } else {
                block.stmts.extend([probe, stmt]);
            }
        }
    }
    fn visit_expr_for_loop_mut(&mut self, expr: &mut syn::ExprForLoop) {
        visit_mut::visit_expr_for_loop_mut(self, expr);
        let line = expr.span().unwrap().line() as u32;
        if let Some(name) = loop_binding(&expr.pat) {
            expr.body.stmts.insert(
                0,
                parse_quote!(
                    crate::trace::hit(#line, Some((stringify!(#name), &#name)));
                ),
            );
        }
    }
    fn visit_arm_mut(&mut self, arm: &mut syn::Arm) {
        visit_mut::visit_arm_mut(self, arm);
        let body = &arm.body;
        let line = body.span().unwrap().line() as u32;
        arm.body = parse_quote!({crate::trace::hit(#line, None); #body});
    }
}

fn loop_binding(pat: &Pat) -> Option<&syn::Ident> {
    match pat {
        Pat::Reference(r) => loop_binding(&r.pat),
        Pat::Ident(id) if id.ident != "a" => Some(&id.ident),
        _ => None,
    }
}
