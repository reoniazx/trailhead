#import bevy_ui::ui_vertex_output::UiVertexOutput
@group(1) @binding(0) var scene: texture_2d<f32>;
@group(1) @binding(1) var tex_sampler: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let p = (in.uv - 0.5) * in.size;
    let r = min(in.size.x * 0.105, in.size.y * 0.27);
    let q = abs(p) - in.size * 0.5 + r;
    let edge = max(q, vec2<f32>(0.0));
    let dist = r - length(edge) - min(max(q.x, q.y), 0.0);
    let normal = sign(p) * normalize(edge + vec2<f32>(0.001));
    let bevel = 1.0 - smoothstep(0.0, r, dist);
    let dim = vec2<f32>(textureDimensions(scene));
    let center = in.position.xy - normal * bevel * bevel * r * 0.78;
    var light = vec3<f32>(0.0);
    // Spiral taps scatter less near the refracting edge.
    for (var i = 0; i < 18; i++) {
        let a = f32(i) * 2.39996;
        let offset = vec2<f32>(cos(a),sin(a)) * sqrt(f32(i)) * r * (0.18 - 0.13 * bevel);
        light += textureSampleLevel(scene,tex_sampler,(center + offset)/dim,0.0).rgb;
    }
    light /= 18.0;
    let shine = pow(abs(dot(normal, vec2<f32>(0.55,0.835))), 5.0);
    let rim = (0.07 + 0.54 * shine) * (1.0 - smoothstep(0.0, r * 0.072, dist));
    let tint = mix(vec3<f32>(0.011,0.015,0.021), vec3<f32>(0.042,0.054,0.064), pow(1.0-in.uv.y, 3.0));
    let color = tint + light * (0.19 + 0.48 * bevel) + vec3<f32>(rim + 0.045 * bevel * shine);
    return vec4<f32>(color, smoothstep(-0.5,0.5,dist));
}
